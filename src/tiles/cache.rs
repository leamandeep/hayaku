use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone)]
pub(crate) struct CachedTile {
    pub bytes: Arc<Vec<u8>>,
    pub etag: String,
    pub content_type: &'static str,
}

pub struct TileCache {
    entries: HashMap<String, CachedTile>,
    order: VecDeque<String>,
    max: usize,
}

impl TileCache {
    pub fn new(max: usize) -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            max: max.max(1),
        }
    }

    pub fn set_max(&mut self, max: usize) {
        self.max = max.max(1);
        while self.order.len() > self.max {
            if let Some(old) = self.order.pop_front() {
                self.entries.remove(&old);
            }
        }
    }

    pub fn max(&self) -> usize {
        self.max
    }

    pub fn get(&self, key: &str) -> Option<CachedTile> {
        self.entries.get(key).cloned()
    }

    pub fn insert(&mut self, key: String, tile: CachedTile) {
        // ponytail: FIFO cap in memory; upgrade to LRU/disk when hit behavior matters.
        if !self.entries.contains_key(&key) {
            if self.order.len() >= self.max {
                if let Some(old) = self.order.pop_front() {
                    self.entries.remove(&old);
                }
            }
            self.order.push_back(key.clone());
        }
        self.entries.insert(key, tile);
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
    }

    /// Remove every entry whose key starts with `prefix`.
    pub fn remove_prefix(&mut self, prefix: &str) -> usize {
        let before = self.entries.len();
        self.entries.retain(|key, _| !key.starts_with(prefix));
        self.order.retain(|key| self.entries.contains_key(key));
        before - self.entries.len()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }
}

/// Bounded FIFO cache of decoded source tiles, keyed by `(ifd, tile_x, tile_y)`.
pub(crate) struct DecodedTileCache {
    entries: HashMap<(u32, u32, u32), Arc<super::raster::RawTile>>,
    order: VecDeque<(u32, u32, u32)>,
    bytes: usize,
    max_bytes: usize,
}

impl DecodedTileCache {
    pub(crate) fn new(max_bytes: usize) -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            bytes: 0,
            max_bytes,
        }
    }

    pub(crate) fn get(&self, key: (u32, u32, u32)) -> Option<Arc<super::raster::RawTile>> {
        self.entries.get(&key).cloned()
    }

    pub(crate) fn insert(&mut self, key: (u32, u32, u32), tile: Arc<super::raster::RawTile>) {
        if self.max_bytes == 0 {
            return;
        }
        let size = tile.byte_len();
        if size > self.max_bytes {
            return;
        }
        if let Some(old) = self.entries.get(&key) {
            let old_size = old.byte_len();
            self.entries.insert(key, tile);
            self.bytes = self.bytes.saturating_sub(old_size) + size;
            return;
        }
        while self.bytes + size > self.max_bytes {
            let Some(old_key) = self.order.pop_front() else {
                break;
            };
            if let Some(old) = self.entries.remove(&old_key) {
                self.bytes = self.bytes.saturating_sub(old.byte_len());
            }
        }
        self.order.push_back(key);
        self.entries.insert(key, tile);
        self.bytes += size;
    }
}

pub(crate) fn make_etag(bytes: &[u8]) -> String {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    format!("\"{:016x}\"", hasher.finish())
}

// Disk cache lives under `<workspaces root>/tile-cache`. Keys are internal
// strings (`ws/layer/z/x/y/ext`), so `~` is a safe separator for prefixes.
const DISK_DIR: &str = "tile-cache";

pub(crate) fn disk_path(root: &Path, key: &str) -> PathBuf {
    root.join(DISK_DIR).join(key.replace('/', "~"))
}

pub(crate) fn disk_key_prefix(ws: &str, layer: &str) -> String {
    format!("{ws}~{layer}~")
}

pub(crate) fn disk_read(root: &Path, key: &str) -> Option<Vec<u8>> {
    std::fs::read(disk_path(root, key)).ok()
}

/// Write a tile to disk and evict oldest files when the cache exceeds `max_mb`.
/// `max_mb == 0` disables the disk cache.
/// ponytail: full-directory scan on every write; add an index if write volume matters.
pub(crate) fn disk_write(root: &Path, key: &str, bytes: &[u8], max_mb: u64) {
    if max_mb == 0 {
        return;
    }
    let dir = root.join(DISK_DIR);
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let path = disk_path(root, key);
    let tmp = path.with_extension("tmp");
    if std::fs::write(&tmp, bytes).is_err() {
        return;
    }
    if std::fs::rename(&tmp, &path).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return;
    }
    let max_bytes = max_mb.saturating_mul(1024 * 1024);
    let Ok(entries) = std::fs::read_dir(&dir) else { return };
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let meta = entry.metadata().ok()?;
            if !meta.is_file() || path.extension().is_some_and(|e| e == "tmp") {
                return None;
            }
            Some((meta.modified().unwrap_or(std::time::UNIX_EPOCH), meta.len(), path))
        })
        .collect();
    let mut total: u64 = files.iter().map(|(_, len, _)| *len).sum();
    if total <= max_bytes {
        return;
    }
    files.sort_by_key(|(modified, _, _)| *modified);
    for (_, len, path) in files {
        if total <= max_bytes {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(len);
        }
    }
}

/// Remove disk entries whose filename starts with `prefix` (empty clears all).
/// Returns the number of files removed.
pub(crate) fn disk_clear(root: &Path, prefix: &str) -> usize {
    let dir = root.join(DISK_DIR);
    let Ok(entries) = std::fs::read_dir(&dir) else { return 0 };
    let mut removed = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if path.is_file() && name.starts_with(prefix) && std::fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_memory_and_disk_prefixes() {
        let mut cache = TileCache::new(10);
        let tile = CachedTile {
            bytes: Arc::new(vec![1, 2, 3]),
            etag: make_etag(&[1, 2, 3]),
            content_type: "image/png",
        };
        cache.insert("ws/a/0/0/0/png".into(), tile.clone());
        cache.insert("ws/b/0/0/0/png".into(), tile);
        assert_eq!(cache.remove_prefix("ws/a/"), 1);
        assert_eq!(cache.len(), 1);

        let dir = std::env::temp_dir().join(format!("hayaku-cache-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        disk_write(&dir, "ws/a/0/0/0/png", &[1, 2, 3], 1);
        disk_write(&dir, "ws/b/0/0/0/png", &[4, 5], 1);
        assert_eq!(disk_read(&dir, "ws/a/0/0/0/png"), Some(vec![1, 2, 3]));
        assert_eq!(disk_clear(&dir, &disk_key_prefix("ws", "a")), 1);
        assert_eq!(disk_read(&dir, "ws/a/0/0/0/png"), None);
        assert_eq!(disk_read(&dir, "ws/b/0/0/0/png"), Some(vec![4, 5]));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
