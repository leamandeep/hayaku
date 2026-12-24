use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};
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

    pub fn len(&self) -> usize {
        self.entries.len()
    }
}

pub(crate) fn make_etag(bytes: &[u8]) -> String {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    format!("\"{:016x}\"", hasher.finish())
}
