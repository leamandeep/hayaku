use std::path::Path;

use super::BoxError;
use super::workspace::CONFIG_FILE;

const DEMO_TOML: &str = include_str!("../../workspaces/demo/workspace.toml");
const DEMO_DATA: &[u8] = include_bytes!("../../workspaces/demo/data/population_hex.tif");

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
    std::fs::write(dir.join("data").join("population_hex.tif"), DEMO_DATA)?;
    Ok(true)
}
