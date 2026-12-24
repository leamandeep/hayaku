pub mod settings;
pub mod workspace;

use std::collections::HashSet;
use std::error::Error;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub type BoxError = Box<dyn Error + Send + Sync>;

/// Resolve a layer source: URLs stay as-is, local relative paths are relative to the workspace folder.
pub fn resolve_source(base_dir: &Path, source: &str) -> PathBuf {
    let p = Path::new(source);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        base_dir.join(p)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub layers: Vec<LayerConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LayerConfig {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
    /// Override CRS for vector sources when it can't be detected (e.g. a shapefile without .prj).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub epsg: Option<u16>,
    /// Child layers: when present this entry is a group layer that can nest rasters, vectors and more groups.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<LayerConfig>,
}

impl Config {
    pub fn parse(text: &str) -> Result<Self, BoxError> {
        let cfg: Config = toml::from_str(text)?;
        cfg.validate()?;
        Ok(cfg)
    }

    pub fn to_text(&self) -> Result<String, BoxError> {
        Ok(toml::to_string_pretty(self)?)
    }

    /// Find the child layer list of the root (None) or of the named group.
    pub fn parent_layers_mut<'a>(
        layers: &'a mut Vec<LayerConfig>,
        group: Option<&str>,
    ) -> Result<&'a mut Vec<LayerConfig>, BoxError> {
        let Some(group_name) = group else {
            return Ok(layers);
        };
        for layer in layers.iter_mut() {
            if layer.name == group_name && !layer.layers.is_empty() {
                return Ok(&mut layer.layers);
            }
            if let Some(found) = find_group_mut(&mut layer.layers, group_name) {
                return Ok(found);
            }
        }
        Err(format!("layer group {group_name:?} not found").into())
    }

    fn validate(&self) -> Result<(), BoxError> {
        let mut seen = HashSet::new();
        for layer in &self.layers {
            validate_layer(layer, &mut seen)?;
        }
        Ok(())
    }
}

fn find_group_mut<'a>(
    layers: &'a mut Vec<LayerConfig>,
    group_name: &str,
) -> Option<&'a mut Vec<LayerConfig>> {
    for layer in layers.iter_mut() {
        if layer.name == group_name && !layer.layers.is_empty() {
            return Some(&mut layer.layers);
        }
        if let Some(found) = find_group_mut(&mut layer.layers, group_name) {
            return Some(found);
        }
    }
    None
}

/// Remove the layer with matching name from anywhere in the tree.
pub fn remove_layer(layers: &mut Vec<LayerConfig>, name: &str) -> Option<LayerConfig> {
    if let Some(pos) = layers.iter().position(|l| l.name == name) {
        return Some(layers.remove(pos));
    }
    for layer in layers.iter_mut() {
        if let Some(found) = remove_layer(&mut layer.layers, name) {
            return Some(found);
        }
    }
    None
}

/// Locate a layer (anywhere in tree) by name.
pub fn find_layer<'a>(layers: &'a mut Vec<LayerConfig>, name: &str) -> Option<&'a mut LayerConfig> {
    for layer in layers.iter_mut() {
        if layer.name == name {
            return Some(layer);
        }
        if let Some(found) = find_layer(&mut layer.layers, name) {
            return Some(found);
        }
    }
    None
}

fn validate_layer(layer: &LayerConfig, seen: &mut HashSet<String>) -> Result<(), BoxError> {
    if layer.name.is_empty()
        || !layer
            .name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(format!("invalid layer name {:?}: use letters, digits, '-' or '_'", layer.name).into());
    }
    if !seen.insert(layer.name.clone()) {
        return Err(format!("duplicate layer name {:?}", layer.name).into());
    }
    let is_group = !layer.layers.is_empty();
    if is_group {
        if !layer.source.is_empty() {
            return Err(format!("layer group {:?} cannot have a source", layer.name).into());
        }
        for child in &layer.layers {
            validate_layer(child, seen)?;
        }
    } else if layer.source.is_empty() {
        return Err(format!("layer {:?} needs a source or child layers", layer.name).into());
    }
    Ok(())
}
