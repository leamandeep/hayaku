use std::path::Path;

use super::BoxError;
use super::workspace::CONFIG_FILE;

const DEMO_TOML: &str = include_str!("../../workspaces/demo/workspace.toml");
const DEMO_RAINFALL: &[u8] = include_bytes!("../../workspaces/demo/data/rainfall.tif");
const DEMO_HIGHWAYS: &[u8] = include_bytes!("../../workspaces/demo/data/india_roads.gpkg");

/// Seed the bundled demo workspace on a fresh install (no workspaces yet).
/// Returns true when the demo was created.
pub fn seed_if_empty(root: &Path) -> Result<bool, BoxError> {
    if root.join("demo").exists() {
        return Ok(false);
    }
    let has_workspace = std::fs::read_dir(root)?
        .flatten()
        .any(|entry| entry.path().join(CONFIG_FILE).is_file());
    if has_workspace {
        return Ok(false);
    }
    let dir = root.join("demo");
    std::fs::create_dir_all(dir.join("data"))?;
    std::fs::write(dir.join(CONFIG_FILE), DEMO_TOML)?;
    std::fs::write(dir.join("data").join("rainfall.tif"), DEMO_RAINFALL)?;
    std::fs::write(dir.join("data").join("india_roads.gpkg"), DEMO_HIGHWAYS)?;
    Ok(true)
}

/// Upgrade an untouched legacy bundled demo (Rwanda population layer) to the India sample.
pub fn upgrade_legacy_demo(root: &Path) -> Result<bool, BoxError> {
    let dir = root.join("demo");
    let config = dir.join(CONFIG_FILE);
    let Ok(text) = std::fs::read_to_string(&config) else {
        return Ok(false);
    };
    let legacy = text.contains("name = \"population_hex\"")
        && text.contains("source = \"data/population_hex.tif\"");
    let unstyled_india = text.contains("name = \"rainfall\"")
        && text.contains("name = \"highways\"")
        && !text.contains("color_ramp");
    if !legacy && !unstyled_india {
        return Ok(false);
    }
    std::fs::create_dir_all(dir.join("data"))?;
    std::fs::write(dir.join("data").join("rainfall.tif"), DEMO_RAINFALL)?;
    std::fs::write(dir.join("data").join("india_roads.gpkg"), DEMO_HIGHWAYS)?;
    let _ = std::fs::remove_file(dir.join("data").join("population_hex.tif"));
    std::fs::write(config, DEMO_TOML)?;
    Ok(true)
}
