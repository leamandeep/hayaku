use std::path::Path;

use super::BoxError;
use super::workspace::CONFIG_FILE;

const DEMO_TOML: &str = include_str!("../../workspaces/demo/workspace.toml");
const DEMO_RAINFALL: &[u8] = include_bytes!("../../workspaces/demo/data/rainfall.tif");
const DEMO_HIGHWAYS: &[u8] = include_bytes!("../../workspaces/demo/data/india_roads.gpkg");

const SEED_MARKER: &str = ".demo-seeded";

/// Seed the bundled demo workspace once on a fresh install (no workspaces yet).
/// Once the root has any workspace, the demo is never recreated or overwritten.
/// Returns true when the demo was created.
pub fn seed_if_empty(root: &Path) -> Result<bool, BoxError> {
    let marker = root.join(SEED_MARKER);
    if marker.exists() {
        return Ok(false);
    }
    let has_workspace = std::fs::read_dir(root)?
        .flatten()
        .any(|entry| entry.path().join(CONFIG_FILE).is_file());
    if root.join("demo").exists() || has_workspace {
        let _ = std::fs::write(&marker, "1");
        return Ok(false);
    }
    let dir = root.join("demo");
    std::fs::create_dir_all(dir.join("data"))?;
    std::fs::write(dir.join(CONFIG_FILE), DEMO_TOML)?;
    std::fs::write(dir.join("data").join("rainfall.tif"), DEMO_RAINFALL)?;
    std::fs::write(dir.join("data").join("india_roads.gpkg"), DEMO_HIGHWAYS)?;
    std::fs::write(&marker, "1")?;
    Ok(true)
}
