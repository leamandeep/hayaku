use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::{BoxError, Config};
use crate::layer::Layer;

pub const CONFIG_FILE: &str = "workspace.toml";

pub const DEFAULT_TOML: &str = "# Hayaku workspace — single source of truth for this workspace.\n\
# Add layers here; nest child layers with [[layers.layers]].\n\
# When auth is enabled in settings.toml, data is private unless marked public:\n\
# [access]\n\
# public = true\n\
#\n\
# [[layers]]\n\
# name = \"example\"\n\
# source = \"path/or/url.tif\"\n";

pub struct Workspace {
    pub name: String,
    pub config: Config,
    pub config_path: PathBuf,
    pub config_text: String,
    pub config_hash: u64,
    pub layers: HashMap<String, Arc<Layer>>,
    pub roots: Vec<(String, Arc<Layer>)>,
}

impl Workspace {
    pub fn service_enabled(&self, name: &str) -> bool {
        self.config.workspace.service_enabled(name)
    }
}

pub fn validate_name(name: &str) -> Result<(), BoxError> {
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(format!("invalid workspace name {name:?}: use letters, digits, '-' or '_'").into());
    }
    Ok(())
}

fn hash_text(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

pub async fn build(name: &str, dir: &Path, text: String) -> Result<Workspace, BoxError> {
    validate_name(name)?;
    let cfg = Config::parse(&text)?;
    let config_hash = hash_text(&text);
    let mut layers = HashMap::new();
    let mut roots = Vec::new();
    for layer_cfg in &cfg.layers {
        let layer = Arc::new(Layer::open(layer_cfg, dir).await?);
        tracing::info!(workspace = name, layer = %layer_cfg.name, source = %layer_cfg.source, "layer loaded");
        collect_flat(&layer_cfg.name, &layer, &mut layers);
        roots.push((layer_cfg.name.clone(), layer));
    }
    Ok(Workspace {
        name: name.to_string(),
        config: cfg,
        config_path: dir.join(CONFIG_FILE),
        config_text: text,
        config_hash,
        layers,
        roots,
    })
}

fn collect_flat(name: &str, layer: &Arc<Layer>, flat: &mut HashMap<String, Arc<Layer>>) {
    flat.insert(name.to_string(), layer.clone());
    if let Layer::Group(children) = layer.as_ref() {
        for (child_name, child) in children {
            collect_flat(child_name, child, flat);
        }
    }
}

/// Create a workspace folder with its default `workspace.toml`.
pub fn create(root: &Path, name: &str) -> Result<PathBuf, BoxError> {
    validate_name(name)?;
    std::fs::create_dir_all(root)?;
    let dir = root.join(name);
    if dir.exists() {
        return Err(format!("workspace {name:?} already exists").into());
    }
    std::fs::create_dir(&dir)?;
    std::fs::write(dir.join(CONFIG_FILE), DEFAULT_TOML)?;
    Ok(dir)
}

/// Re-scan the workspaces folder; reload only workspaces whose `workspace.toml` changed.
/// Returns true when the registry changed (caller should clear caches).
pub async fn sync(
    root: &Path,
    registry: &mut HashMap<String, Arc<Workspace>>,
) -> bool {
    let mut found = Vec::new();
    if let Ok(entries) = std::fs::read_dir(root) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()).map(str::to_string) else {
                continue;
            };
            if validate_name(&name).is_err() || !path.join(CONFIG_FILE).is_file() {
                continue;
            }
            found.push((name, path));
        }
    }

    let mut changed = false;
    for (name, dir) in &found {
        let text = match std::fs::read_to_string(dir.join(CONFIG_FILE)) {
            Ok(t) => t,
            Err(err) => {
                tracing::warn!(workspace = %name, error = %err, "cannot read workspace config");
                continue;
            }
        };
        let hash = hash_text(&text);
        if let Some(existing) = registry.get(name) {
            if existing.config_hash == hash && existing.config_path == dir.join(CONFIG_FILE) {
                continue;
            }
        }
        match build(name, dir, text).await {
            Ok(ws) => {
                tracing::info!(workspace = %name, layers = ws.layers.len(), "workspace loaded");
                registry.insert(name.clone(), Arc::new(ws));
                changed = true;
            }
            Err(err) => {
                tracing::warn!(workspace = %name, error = %err, "workspace failed to load, keeping previous");
            }
        }
    }

    let present: std::collections::HashSet<&str> = found.iter().map(|(n, _)| n.as_str()).collect();
    let before = registry.len();
    registry.retain(|name, _| present.contains(name.as_str()));
    if registry.len() != before {
        changed = true;
    }
    changed
}
