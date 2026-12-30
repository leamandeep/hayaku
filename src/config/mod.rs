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
    #[serde(default, skip_serializing_if = "WorkspaceSettings::is_default")]
    pub workspace: WorkspaceSettings,
    #[serde(default, skip_serializing_if = "AccessConfig::is_default")]
    pub access: AccessConfig,
    #[serde(default)]
    pub layers: Vec<LayerConfig>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct WorkspaceSettings {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub namespace_uri: String,
    pub default: bool,
    pub isolated: bool,
    pub enabled: bool,
    pub services: ServiceSettings,
}

impl Default for WorkspaceSettings {
    fn default() -> Self {
        Self {
            namespace_uri: String::new(),
            default: false,
            isolated: false,
            enabled: true,
            services: ServiceSettings::default(),
        }
    }
}

impl WorkspaceSettings {
    pub fn is_default(&self) -> bool {
        self.namespace_uri.is_empty()
            && !self.default
            && !self.isolated
            && self.enabled
            && self.services.is_default()
    }

    pub fn service_enabled(&self, name: &str) -> bool {
        if !self.enabled {
            return false;
        }
        if name.eq_ignore_ascii_case("tiles") {
            return true;
        }
        self.services.enabled(name)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ServiceSettings {
    #[serde(default = "default_true")]
    pub wms: bool,
    #[serde(default = "default_true")]
    pub wfs: bool,
    #[serde(default = "default_true")]
    pub wcs: bool,
    #[serde(default = "default_true")]
    pub wmts: bool,
    #[serde(default = "default_true")]
    pub ogcapi: bool,
}

impl Default for ServiceSettings {
    fn default() -> Self {
        Self { wms: true, wfs: true, wcs: true, wmts: true, ogcapi: true }
    }
}

impl ServiceSettings {
    pub fn is_default(&self) -> bool {
        self.wms && self.wfs && self.wcs && self.wmts && self.ogcapi
    }

    pub fn enabled(&self, name: &str) -> bool {
        match name.to_ascii_lowercase().as_str() {
            "wms" => self.wms,
            "wfs" => self.wfs,
            "wcs" => self.wcs,
            "wmts" => self.wmts,
            "ogcapi" | "ogc-api" | "features" => self.ogcapi,
            _ => false,
        }
    }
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
