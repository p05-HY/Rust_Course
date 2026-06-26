use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tokio::sync::RwLock;

use crate::error::KvError;

#[derive(Debug, Clone)]
pub struct ValueEntry {
    pub value: String,
    pub expires_at: Option<chrono::DateTime<chrono::Utc>>,
}

/// Server statistics tracked with atomic counters.
#[derive(Debug, Default)]
pub struct Stats {
    pub total_sets: AtomicU64,
    pub total_gets: AtomicU64,
    pub total_dels: AtomicU64,
    pub total_expires: AtomicU64,
    pub total_incrs: AtomicU64,
    pub total_connections: AtomicU64,
    pub expired_cleaned: AtomicU64,
}

impl Stats {
    /// Return a snapshot of current stats as a HashMap.
    pub fn snapshot(&self) -> HashMap<String, u64> {
        let mut m = HashMap::new();
        m.insert("total_sets".into(), self.total_sets.load(Ordering::Relaxed));
        m.insert("total_gets".into(), self.total_gets.load(Ordering::Relaxed));
        m.insert("total_dels".into(), self.total_dels.load(Ordering::Relaxed));
        m.insert(
            "total_expires".into(),
            self.total_expires.load(Ordering::Relaxed),
        );
        m.insert(
            "total_incrs".into(),
            self.total_incrs.load(Ordering::Relaxed),
        );
        m.insert(
            "total_connections".into(),
            self.total_connections.load(Ordering::Relaxed),
        );
        m.insert(
            "expired_cleaned".into(),
            self.expired_cleaned.load(Ordering::Relaxed),
        );
        m
    }
}

#[derive(Debug, Clone)]
pub struct Store {
    data: Arc<RwLock<HashMap<String, ValueEntry>>>,
    pub stats: Arc<Stats>,
}

impl Store {
    pub fn new() -> Self {
        Store {
            data: Arc::new(RwLock::new(HashMap::new())),
            stats: Arc::new(Stats::default()),
        }
    }

    pub fn from_data(data: HashMap<String, ValueEntry>) -> Self {
        Store {
            data: Arc::new(RwLock::new(data)),
            stats: Arc::new(Stats::default()),
        }
    }

    /// Return a reference to the stats for external reading (e.g., INFO command).
    pub fn stats_ref(&self) -> &Arc<Stats> {
        &self.stats
    }

    /// Return the number of keys currently in the store.
    pub async fn dbsize(&self) -> usize {
        self.data.read().await.len()
    }

    // ── Basic CRUD ──

    pub async fn set(&self, key: String, value: String, ttl_seconds: Option<u64>) {
        let expires_at =
            ttl_seconds.map(|sec| chrono::Utc::now() + chrono::Duration::seconds(sec as i64));
        let entry = ValueEntry { value, expires_at };
        self.data.write().await.insert(key, entry);
        self.stats.total_sets.fetch_add(1, Ordering::Relaxed);
    }

    pub async fn get(&self, key: &str) -> Option<String> {
        self.stats.total_gets.fetch_add(1, Ordering::Relaxed);
        let data = self.data.read().await;
        let entry = data.get(key)?;
        if let Some(expires_at) = entry.expires_at {
            if chrono::Utc::now() > expires_at {
                return None;
            }
        }
        Some(entry.value.clone())
    }

    /// Get multiple keys atomically under a single read lock.
    pub async fn mget(&self, keys: &[String]) -> Vec<Option<String>> {
        self.stats
            .total_gets
            .fetch_add(keys.len() as u64, Ordering::Relaxed);
        let data = self.data.read().await;
        let now = chrono::Utc::now();
        keys.iter()
            .map(|k| {
                data.get(k).and_then(|entry| {
                    if entry.expires_at.is_some_and(|exp| now > exp) {
                        None
                    } else {
                        Some(entry.value.clone())
                    }
                })
            })
            .collect()
    }

    pub async fn del(&self, key: &str) -> Result<(), KvError> {
        let mut data = self.data.write().await;
        match data.remove(key) {
            Some(_) => {
                self.stats.total_dels.fetch_add(1, Ordering::Relaxed);
                Ok(())
            }
            None => Err(KvError::KeyNotFound(key.to_string())),
        }
    }

    /// Set multiple key-value pairs under a single write lock (atomic batch).
    pub async fn mset(&self, pairs: Vec<(String, String)>) {
        let mut data = self.data.write().await;
        let count = pairs.len() as u64;
        for (key, value) in pairs {
            let entry = ValueEntry {
                value,
                expires_at: None,
            };
            data.insert(key, entry);
        }
        self.stats.total_sets.fetch_add(count, Ordering::Relaxed);
    }

    // ── Atomic counter operations ──

    /// Increment the integer value of `key` by 1. If the key does not exist,
    /// it is set to 0 before the increment. Returns the new value.
    pub async fn incr(&self, key: &str) -> Result<i64, KvError> {
        self.incr_by(key, 1).await
    }

    /// Decrement the integer value of `key` by 1.
    pub async fn decr(&self, key: &str) -> Result<i64, KvError> {
        self.incr_by(key, -1).await
    }

    /// Increment the integer value of `key` by `delta`. If the key does not
    /// exist, it is set to 0 before applying the delta.
    pub async fn incr_by(&self, key: &str, delta: i64) -> Result<i64, KvError> {
        self.stats.total_incrs.fetch_add(1, Ordering::Relaxed);
        let mut data = self.data.write().await;

        let entry = data.get_mut(key);
        match entry {
            Some(entry) => {
                // Check expiry
                if entry.expires_at.is_some_and(|exp| chrono::Utc::now() > exp) {
                    // Key expired — treat as non-existent, start from 0
                    let new_val = delta;
                    let value = ValueEntry {
                        value: new_val.to_string(),
                        expires_at: None,
                    };
                    data.insert(key.to_string(), value);
                    Ok(new_val)
                } else {
                    let current: i64 = entry
                        .value
                        .parse()
                        .map_err(|_| KvError::Parse("value is not an integer".into()))?;
                    let new_val = current + delta;
                    entry.value = new_val.to_string();
                    Ok(new_val)
                }
            }
            None => {
                let new_val = delta;
                let value = ValueEntry {
                    value: new_val.to_string(),
                    expires_at: None,
                };
                data.insert(key.to_string(), value);
                Ok(new_val)
            }
        }
    }

    /// Decrement by a specific amount.
    pub async fn decr_by(&self, key: &str, delta: i64) -> Result<i64, KvError> {
        self.incr_by(key, -delta).await
    }

    // ── Key inspection ──

    pub async fn exists(&self, key: &str) -> bool {
        self.get(key).await.is_some()
    }

    pub async fn ttl(&self, key: &str) -> Option<i64> {
        let data = self.data.read().await;
        let entry = data.get(key)?;
        match entry.expires_at {
            Some(expires_at) => {
                let remaining = (expires_at - chrono::Utc::now()).num_seconds();
                if remaining <= 0 {
                    None
                } else {
                    Some(remaining)
                }
            }
            None => None,
        }
    }

    pub async fn keys(&self) -> Vec<String> {
        let data = self.data.read().await;
        let now = chrono::Utc::now();
        data.iter()
            .filter(|(_, entry)| entry.expires_at.is_none_or(|exp| now <= exp))
            .map(|(k, _)| k.clone())
            .collect()
    }

    // ── Database-level operations ──

    /// Remove all keys from the store.
    pub async fn flushdb(&self) -> usize {
        let mut data = self.data.write().await;
        let count = data.len();
        data.clear();
        count
    }

    // ── Maintenance ──

    #[allow(dead_code)]
    pub async fn len(&self) -> usize {
        self.data.read().await.len()
    }

    #[allow(dead_code)]
    pub async fn is_empty(&self) -> bool {
        self.data.read().await.is_empty()
    }

    pub async fn cleanup_expired(&self) -> usize {
        let mut data = self.data.write().await;
        let now = chrono::Utc::now();
        let expired_keys: Vec<String> = data
            .iter()
            .filter(|(_, entry)| entry.expires_at.is_some_and(|exp| now > exp))
            .map(|(k, _)| k.clone())
            .collect();
        let count = expired_keys.len();
        for k in &expired_keys {
            data.remove(k);
        }
        self.stats
            .expired_cleaned
            .fetch_add(count as u64, Ordering::Relaxed);
        count
    }
}

impl Default for Store {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_set_and_get() {
        let store = Store::new();
        store
            .set("hello".to_string(), "world".to_string(), None)
            .await;
        assert_eq!(store.get("hello").await, Some("world".to_string()));
    }

    #[tokio::test]
    async fn test_get_nonexistent() {
        let store = Store::new();
        assert_eq!(store.get("missing").await, None);
    }

    #[tokio::test]
    async fn test_del_existing() {
        let store = Store::new();
        store
            .set("key".to_string(), "value".to_string(), None)
            .await;
        assert!(store.del("key").await.is_ok());
        assert_eq!(store.get("key").await, None);
    }

    #[tokio::test]
    async fn test_del_nonexistent() {
        let store = Store::new();
        assert!(store.del("missing").await.is_err());
    }

    #[tokio::test]
    async fn test_exists() {
        let store = Store::new();
        store.set("a".into(), "1".into(), None).await;
        assert!(store.exists("a").await);
        assert!(!store.exists("b").await);
    }

    #[tokio::test]
    async fn test_ttl() {
        let store = Store::new();
        store.set("temp".into(), "val".into(), Some(3600)).await;
        let ttl = store.ttl("temp").await;
        assert!(ttl.is_some());
        assert!(ttl.unwrap() > 0);
    }

    #[tokio::test]
    async fn test_ttl_no_expiry() {
        let store = Store::new();
        store.set("perm".into(), "val".into(), None).await;
        assert_eq!(store.ttl("perm").await, None);
    }

    #[tokio::test]
    async fn test_keys() {
        let store = Store::new();
        store.set("k1".into(), "v1".into(), None).await;
        store.set("k2".into(), "v2".into(), None).await;
        let keys = store.keys().await;
        assert_eq!(keys.len(), 2);
        assert!(keys.contains(&"k1".to_string()));
        assert!(keys.contains(&"k2".to_string()));
    }

    #[tokio::test]
    async fn test_get_expired_key() {
        let store = Store::new();
        store.set("ephemeral".into(), "val".into(), Some(0)).await;
        tokio::time::sleep(tokio::time::Duration::from_millis(10)).await;
        assert_eq!(store.get("ephemeral").await, None);
    }

    #[tokio::test]
    async fn test_cleanup_expired() {
        let store = Store::new();
        store.set("alive".into(), "ok".into(), None).await;
        store.set("dead".into(), "rip".into(), Some(0)).await;
        tokio::time::sleep(tokio::time::Duration::from_millis(10)).await;
        let cleaned = store.cleanup_expired().await;
        assert_eq!(cleaned, 1);
        assert_eq!(store.len().await, 1);
    }

    #[tokio::test]
    async fn test_concurrent_access() {
        let store = Store::new();
        store.set("shared".into(), "initial".into(), None).await;
        let store_clone = store.clone();
        let handle = tokio::spawn(async move {
            store_clone
                .set("shared".into(), "updated".into(), None)
                .await;
        });
        handle.await.unwrap();
        assert_eq!(store.get("shared").await, Some("updated".to_string()));
    }

    // ── Counter tests ──

    #[tokio::test]
    async fn test_incr_new_key() {
        let store = Store::new();
        let val = store.incr("counter").await.unwrap();
        assert_eq!(val, 1);
        assert_eq!(store.get("counter").await, Some("1".to_string()));
    }

    #[tokio::test]
    async fn test_incr_existing_key() {
        let store = Store::new();
        store.set("counter".into(), "10".into(), None).await;
        let val = store.incr("counter").await.unwrap();
        assert_eq!(val, 11);
    }

    #[tokio::test]
    async fn test_decr_key() {
        let store = Store::new();
        store.set("counter".into(), "10".into(), None).await;
        let val = store.decr("counter").await.unwrap();
        assert_eq!(val, 9);
    }

    #[tokio::test]
    async fn test_incr_by() {
        let store = Store::new();
        let val = store.incr_by("score", 100).await.unwrap();
        assert_eq!(val, 100);
        let val = store.incr_by("score", -30).await.unwrap();
        assert_eq!(val, 70);
    }

    #[tokio::test]
    async fn test_decr_by() {
        let store = Store::new();
        store.set("n".into(), "50".into(), None).await;
        let val = store.decr_by("n", 20).await.unwrap();
        assert_eq!(val, 30);
    }

    #[tokio::test]
    async fn test_incr_on_non_integer_value() {
        let store = Store::new();
        store.set("name".into(), "Alice".into(), None).await;
        let result = store.incr("name").await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_incr_on_expired_key() {
        let store = Store::new();
        store.set("tmp".into(), "5".into(), Some(0)).await;
        tokio::time::sleep(tokio::time::Duration::from_millis(10)).await;
        let val = store.incr("tmp").await.unwrap();
        assert_eq!(val, 1);
    }

    // ── Batch operation tests ──

    #[tokio::test]
    async fn test_mget() {
        let store = Store::new();
        store.set("a".into(), "1".into(), None).await;
        store.set("b".into(), "2".into(), None).await;
        let keys: Vec<String> = vec!["a".into(), "b".into(), "c".into()];
        let results = store.mget(&keys).await;
        assert_eq!(results[0], Some("1".to_string()));
        assert_eq!(results[1], Some("2".to_string()));
        assert_eq!(results[2], None);
    }

    #[tokio::test]
    async fn test_mset() {
        let store = Store::new();
        let pairs: Vec<(String, String)> = vec![
            ("x".into(), "10".into()),
            ("y".into(), "20".into()),
            ("z".into(), "30".into()),
        ];
        store.mset(pairs).await;
        assert_eq!(store.get("x").await, Some("10".to_string()));
        assert_eq!(store.get("y").await, Some("20".to_string()));
        assert_eq!(store.get("z").await, Some("30".to_string()));
        assert_eq!(store.len().await, 3);
    }

    // ── Database-level tests ──

    #[tokio::test]
    async fn test_flushdb() {
        let store = Store::new();
        store.set("k1".into(), "v1".into(), None).await;
        store.set("k2".into(), "v2".into(), None).await;
        assert_eq!(store.len().await, 2);
        let removed = store.flushdb().await;
        assert_eq!(removed, 2);
        assert_eq!(store.len().await, 0);
    }

    #[tokio::test]
    async fn test_dbsize() {
        let store = Store::new();
        assert_eq!(store.dbsize().await, 0);
        store.set("a".into(), "1".into(), None).await;
        assert_eq!(store.dbsize().await, 1);
    }

    // ── Stats tests ──

    #[tokio::test]
    async fn test_stats_tracking() {
        let store = Store::new();
        store.set("k".into(), "v".into(), None).await;
        let _ = store.get("k").await;
        let _ = store.del("k").await;

        let snap = store.stats.snapshot();
        assert_eq!(snap["total_sets"], 1);
        assert_eq!(snap["total_gets"], 1);
        assert_eq!(snap["total_dels"], 1);
    }
}
