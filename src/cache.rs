//! Offline recitation audio cache index with deterministic LRU eviction.

use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheEntry {
    pub key: String,
    pub bytes: u64,
    pub last_used_ms: u64,
    pub expires_at_ms: u64,
    pub protected_full_mushaf: bool,
    pub sha256: String,
}

#[derive(Debug, Default)]
pub struct RecitationCacheIndex {
    entries: HashMap<String, CacheEntry>,
}

impl RecitationCacheIndex {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn put(&mut self, entry: CacheEntry) {
        self.entries.insert(entry.key.clone(), entry);
    }

    pub fn get(&self, key: &str, now_ms: u64) -> Option<&CacheEntry> {
        self.entries
            .get(key)
            .filter(|e| e.expires_at_ms == 0 || e.expires_at_ms > now_ms)
    }

    pub fn touch(&mut self, key: &str, now_ms: u64) {
        if let Some(entry) = self.entries.get_mut(key) {
            entry.last_used_ms = now_ms;
        }
    }

    pub fn delete(&mut self, key: &str) -> bool {
        self.entries.remove(key).is_some()
    }

    pub fn total_bytes(&self) -> u64 {
        self.entries.values().map(|e| e.bytes).sum()
    }

    /// Evicts expired entries first, then least-recently-used unprotected entries
    /// until `total_bytes <= limit_bytes`. Returns evicted keys.
    pub fn trim(&mut self, now_ms: u64, limit_bytes: u64, keep: &HashSet<String>) -> Vec<String> {
        let mut evicted = Vec::new();

        // 1. Remove expired entries
        let expired: Vec<String> = self
            .entries
            .values()
            .filter(|e| e.expires_at_ms != 0 && e.expires_at_ms <= now_ms)
            .map(|e| e.key.clone())
            .collect();
        for k in expired {
            self.entries.remove(&k);
            evicted.push(k);
        }

        // 2. Evict LRU unprotected entries not in `keep`
        let mut total = self.total_bytes();
        if total <= limit_bytes {
            return evicted;
        }
        let mut candidates: Vec<(u64, String, u64)> = self
            .entries
            .values()
            .filter(|e| !e.protected_full_mushaf && !keep.contains(&e.key))
            .map(|e| (e.last_used_ms, e.key.clone(), e.bytes))
            .collect();
        candidates.sort_by_key(|(used, _, _)| *used);

        for (_, key, bytes) in candidates {
            if total <= limit_bytes {
                break;
            }
            if self.entries.remove(&key).is_some() {
                total = total.saturating_sub(bytes);
                evicted.push(key);
            }
        }
        evicted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lru_evicts_oldest_unprotected_entry() {
        let mut idx = RecitationCacheIndex::new();
        idx.put(CacheEntry {
            key: "hafs/001.opus".into(),
            bytes: 100,
            last_used_ms: 10,
            expires_at_ms: 0,
            protected_full_mushaf: false,
            sha256: "a".into(),
        });
        idx.put(CacheEntry {
            key: "hafs/002.opus".into(),
            bytes: 200,
            last_used_ms: 20,
            expires_at_ms: 0,
            protected_full_mushaf: false,
            sha256: "b".into(),
        });
        let evicted = idx.trim(100, 200, &HashSet::new());
        assert_eq!(evicted, vec!["hafs/001.opus".to_string()]);
        assert_eq!(idx.total_bytes(), 200);
    }
}
