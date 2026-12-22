//! Verified geometry kept in memory between calls of a long-lived server or MCP process.
//!
//! Entries are keyed by content hash; blobs are content-addressed and immutable, so an entry
//! never goes stale. A hit reads only the database record, not the blob file, so a blob that
//! is damaged or deleted after its first load is noticed only by a new process or by
//! `storage verify`.
use splendor_kernel::GeometryHandle;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Counters since the engine opened, and current occupancy.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GeometryCacheStats {
    pub hits: u64,
    pub misses: u64,
    pub entries: usize,
    /// Blob file bytes of the cached entries; parsed geometry is usually smaller.
    pub bytes: u64,
}

struct Entry {
    handle: Arc<GeometryHandle>,
    bytes: u64,
    used: u64,
}

#[derive(Default)]
struct Inner {
    entries: HashMap<String, Entry>,
    bytes: u64,
    clock: u64,
    hits: u64,
    misses: u64,
}

pub(crate) struct GeometryCache {
    inner: Mutex<Inner>,
    capacity: u64,
}

impl GeometryCache {
    pub(crate) fn new(capacity: u64) -> Self {
        Self {
            inner: Mutex::default(),
            capacity,
        }
    }

    pub(crate) fn get(&self, content_hash: &str) -> Option<Arc<GeometryHandle>> {
        let mut inner = self.lock();
        inner.clock += 1;
        let clock = inner.clock;
        let found = inner.entries.get_mut(content_hash).map(|entry| {
            entry.used = clock;
            entry.handle.clone()
        });
        match found {
            Some(_) => inner.hits += 1,
            None => inner.misses += 1,
        }
        found
    }

    /// Keep `handle`, evicting the least recently used entries beyond the byte budget.
    pub(crate) fn insert(&self, content_hash: String, handle: Arc<GeometryHandle>, bytes: u64) {
        if bytes > self.capacity {
            return;
        }
        let mut inner = self.lock();
        inner.clock += 1;
        let used = inner.clock;
        let entry = Entry {
            handle,
            bytes,
            used,
        };
        if let Some(old) = inner.entries.insert(content_hash, entry) {
            inner.bytes -= old.bytes;
        }
        inner.bytes += bytes;
        while inner.bytes > self.capacity {
            let Some(oldest) = inner
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.used)
                .map(|(hash, _)| hash.clone())
            else {
                break;
            };
            if let Some(old) = inner.entries.remove(&oldest) {
                inner.bytes -= old.bytes;
            }
        }
    }

    pub(crate) fn stats(&self) -> GeometryCacheStats {
        let inner = self.lock();
        GeometryCacheStats {
            hits: inner.hits,
            misses: inner.misses,
            entries: inner.entries.len(),
            bytes: inner.bytes,
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // Every update leaves the map consistent, so a poisoned lock is still usable.
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use splendor_kernel::{GeometryKernel, PrimitiveSpec};

    fn handle() -> Arc<GeometryHandle> {
        Arc::new(
            splendor_kernel_mesh::ManifoldMeshKernel::new()
                .create_primitive(PrimitiveSpec::Cube { size: 1.0 })
                .expect("cube"),
        )
    }

    #[test]
    fn eviction_keeps_recently_used_entries_within_the_budget() {
        let cache = GeometryCache::new(100);
        cache.insert("a".into(), handle(), 40);
        cache.insert("b".into(), handle(), 40);
        assert!(cache.get("a").is_some());
        cache.insert("c".into(), handle(), 40);
        assert!(cache.get("b").is_none(), "least recently used is evicted");
        assert!(cache.get("a").is_some());
        assert!(cache.get("c").is_some());
        cache.insert("huge".into(), handle(), 101);
        assert!(cache.get("huge").is_none(), "never exceed the budget");
        let stats = cache.stats();
        assert_eq!((stats.entries, stats.bytes), (2, 80));
    }
}
