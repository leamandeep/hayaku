pub mod demo;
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

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AccessConfig {
    /// When false, data requests require auth (once auth is enabled in settings.toml).
    #[serde(default)]
    pub public: bool,
}

impl AccessConfig {
    fn is_default(&self) -> bool {
        !self.public
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default, skip_serializing_if = "AccessConfig::is_default")]
    pub access: AccessConfig,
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
    /// Optional declarative vector style.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<StyleConfig>,
    #[serde(default, skip_serializing_if = "AccessConfig::is_default")]
    pub access: AccessConfig,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct StyleConfig {
    /// Fill colour as `#rgb`, `#rrggbb` or `#rrggbbaa`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    /// Stroke/line/point colour as `#rgb`, `#rrggbb` or `#rrggbbaa`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<String>,
    /// Line width in pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f32>,
    /// Extra opacity multiplier, 0..=1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_zoom: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_zoom: Option<u32>,
    /// Feature property to draw as a label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Colour ramp for single-band rasters (ascending data values).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub color_ramp: Vec<ColorStop>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ColorStop {
    pub value: f32,
    pub color: String,
}

pub fn normalize_color_stops(stops: &mut [ColorStop]) {
    let mut prev: Option<f32> = None;
    for stop in stops {
        if !stop.value.is_finite() {
            let base = prev.unwrap_or(0.0);
            let step = (base.abs() * 0.01).max(1.0);
            stop.value = if stop.value.is_sign_negative() { base - step } else { base + step };
        }
        prev = Some(stop.value);
    }
}

impl Config {
    pub fn parse(text: &str) -> Result<Self, BoxError> {
        let mut cfg: Config = toml::from_str(text)?;
        normalize_layers(&mut cfg.layers);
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

fn normalize_layers(layers: &mut [LayerConfig]) {
    for layer in layers {
        if let Some(style) = layer.style.as_mut() {
            normalize_color_stops(&mut style.color_ramp);
        }
        if !layer.layers.is_empty() {
            normalize_layers(&mut layer.layers);
        }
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

/// Read-only lookup of a layer anywhere in the tree.
pub fn find_layer_ref<'a>(layers: &'a [LayerConfig], name: &str) -> Option<&'a LayerConfig> {
    for layer in layers {
        if layer.name == name {
            return Some(layer);
        }
        if let Some(found) = find_layer_ref(&layer.layers, name) {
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
    if let Some(style) = &layer.style {
        if style.width.is_some_and(|w| !w.is_finite() || w <= 0.0) {
            return Err(format!("layer {:?}: style.width must be greater than 0", layer.name).into());
        }
        if style.opacity.is_some_and(|o| !(0.0..=1.0).contains(&o)) {
            return Err(format!("layer {:?}: style.opacity must be between 0 and 1", layer.name).into());
        }
        if let (Some(min), Some(max)) = (style.min_zoom, style.max_zoom) {
            if min > max {
                return Err(format!("layer {:?}: style.min_zoom cannot exceed style.max_zoom", layer.name).into());
            }
        }
    }
    Ok(())
}
