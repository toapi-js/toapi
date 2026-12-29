//! Server-side response caches for Toapi: implementations of
//! [`toapi_core::Cache`] to pass to `Api::cache`.
//!
//! Like the TypeScript `@toapi/cache`, [`InMemoryCache`] and
//! [`FilesystemCache`] are SQLite databases (through `sqlx`): one in memory,
//! one in a file that survives restarts.
//!
//! ```ignore
//! Api::new("Users", "1.0.0").cache(Arc::new(InMemoryCache::new()))
//! Api::new("Users", "1.0.0").cache(Arc::new(FilesystemCache::new("cache.db")))
//! ```
//!
//! With the `redis` feature, `RedisCache` shares entries and invalidations
//! between several server processes.

#[cfg(feature = "redis")]
mod redis;
mod sqlite;

#[cfg(feature = "redis")]
pub use redis::RedisCache;

use std::{path::Path, str::FromStr, time::Duration};

use sqlite::SqliteCache;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqliteSynchronous};
use toapi_core::{BoxFuture, Cache, CacheEntry, Invalidation, Lookup};
use tokio::sync::broadcast;

macro_rules! delegate_cache {
    ($name:ident) => {
        impl Cache for $name {
            fn get<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Lookup> {
                Box::pin(self.0.get(key))
            }

            fn set(
                &self,
                key: String,
                entry: CacheEntry,
                ttl: Duration,
                token: u64,
            ) -> BoxFuture<'_, ()> {
                Box::pin(self.0.set(key, entry, ttl, token))
            }

            fn invalidate(&self, tags: Vec<String>, origin: Option<String>) -> BoxFuture<'_, ()> {
                Box::pin(self.0.invalidate(tags, origin))
            }

            fn subscribe(&self) -> broadcast::Receiver<Invalidation> {
                self.0.subscribe()
            }
        }
    };
}

/// A [`Cache`] in an in-memory SQLite database, for a single server process.
/// Nothing survives a restart.
pub struct InMemoryCache(SqliteCache);

impl InMemoryCache {
    pub fn new() -> Self {
        Self::with_capacity(1024)
    }

    /// `capacity` is how many invalidations a slow stream may fall behind
    /// before it is closed (the client then reconnects and drops its cache).
    pub fn with_capacity(capacity: usize) -> Self {
        let options =
            SqliteConnectOptions::from_str("sqlite::memory:").expect("valid in-memory SQLite URL");
        // every connection to `:memory:` is a database of its own
        InMemoryCache(SqliteCache::new(options, 1, capacity))
    }
}

impl Default for InMemoryCache {
    fn default() -> Self {
        Self::new()
    }
}

delegate_cache!(InMemoryCache);

/// A [`Cache`] in a SQLite database file, created if missing. Entries
/// survive restarts, and processes sharing the file share their entries.
/// Invalidations are only streamed to the clients of the process that made
/// them.
pub struct FilesystemCache(SqliteCache);

impl FilesystemCache {
    pub fn new(path: impl AsRef<Path>) -> Self {
        Self::with_capacity(path, 1024)
    }

    /// See [`InMemoryCache::with_capacity`].
    pub fn with_capacity(path: impl AsRef<Path>, capacity: usize) -> Self {
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .busy_timeout(Duration::from_secs(5));
        FilesystemCache(SqliteCache::new(options, 4, capacity))
    }
}

delegate_cache!(FilesystemCache);

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bytes::Bytes;

    use super::*;

    fn entry(tags: &[&str]) -> CacheEntry {
        CacheEntry {
            body: Bytes::from_static(b"[]"),
            tags: tags.iter().map(|t| t.to_string()).collect(),
            expires_at: None,
        }
    }

    fn token(lookup: Lookup) -> u64 {
        match lookup {
            Lookup::Miss(token) => token,
            Lookup::Hit(_) => panic!("expected a miss"),
        }
    }

    fn fresh_path() -> std::path::PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "toapi-cache-test-{}-{}.db",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_file(&path);
        path
    }

    /// Runs the same tests against both caches.
    macro_rules! cache_tests {
        ($($test:ident: $make:expr,)*) => {$(
            mod $test {
                use super::*;

                #[tokio::test]
                async fn stores_and_invalidates() {
                    let cache = $make;
                    let mut subscription = cache.subscribe();
                    let t = token(cache.get("GET /users").await);
                    cache
                        .set("GET /users".into(), entry(&["users"]), Duration::from_secs(60), t)
                        .await;
                    let Lookup::Hit(hit) = cache.get("GET /users").await else {
                        panic!("expected a hit");
                    };
                    assert_eq!(hit.body, Bytes::from_static(b"[]"));
                    assert_eq!(hit.tags, vec!["users"]);

                    cache
                        .invalidate(vec!["users".into()], Some("session".into()))
                        .await;
                    assert!(matches!(cache.get("GET /users").await, Lookup::Miss(_)));
                    let invalidation = subscription.recv().await.unwrap();
                    assert_eq!(invalidation.tags, vec!["users"]);
                    assert_eq!(invalidation.origin.as_deref(), Some("session"));
                }

                #[tokio::test]
                async fn keeps_entries_of_other_tags() {
                    let cache = $make;
                    let t = token(cache.get("a").await);
                    cache.set("a".into(), entry(&["x", "y"]), Duration::from_secs(60), t).await;
                    cache.set("b".into(), entry(&["z"]), Duration::from_secs(60), t).await;
                    cache.invalidate(vec!["y".into()], None).await;
                    assert!(matches!(cache.get("a").await, Lookup::Miss(_)));
                    assert!(matches!(cache.get("b").await, Lookup::Hit(_)));
                }

                #[tokio::test]
                async fn skips_responses_older_than_an_invalidation() {
                    let cache = $make;
                    let t = token(cache.get("GET /users").await);
                    // the handler runs, then a mutation invalidates the tag
                    cache.invalidate(vec!["users".into()], None).await;
                    cache
                        .set("GET /users".into(), entry(&["users"]), Duration::from_secs(60), t)
                        .await;
                    assert!(matches!(cache.get("GET /users").await, Lookup::Miss(_)));

                    // responses for other tags are stored
                    cache
                        .set("GET /posts".into(), entry(&["posts"]), Duration::from_secs(60), t)
                        .await;
                    assert!(matches!(cache.get("GET /posts").await, Lookup::Hit(_)));
                }

                #[tokio::test]
                async fn expires_entries() {
                    let cache = $make;
                    let t = token(cache.get("GET /users").await);
                    cache
                        .set("GET /users".into(), entry(&[]), Duration::from_millis(50), t)
                        .await;
                    assert!(matches!(cache.get("GET /users").await, Lookup::Hit(_)));
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    assert!(matches!(cache.get("GET /users").await, Lookup::Miss(_)));
                }

                #[tokio::test]
                async fn forgets_old_invalidations() {
                    let cache = $make;
                    cache.0.set_prune_interval(Duration::ZERO);
                    let old = token(cache.get("GET /users").await);
                    cache.invalidate(vec!["user:1".into()], None).await;
                    cache.invalidate(vec!["user:2".into()], None).await;
                    // the first pruning remembers the generation, the second
                    // forgets the tags invalidated before it
                    cache.invalidate(vec!["user:3".into()], None).await;
                    assert!(cache.0.remembered_invalidations().await < 3);

                    // a lookup from before the forgotten invalidations isn't
                    // stored, even for tags it can no longer check
                    cache
                        .set("GET /users/1".into(), entry(&["user:1"]), Duration::from_secs(60), old)
                        .await;
                    assert!(matches!(cache.get("GET /users/1").await, Lookup::Miss(_)));

                    // a fresh lookup is
                    let fresh = token(cache.get("GET /users/1").await);
                    cache
                        .set("GET /users/1".into(), entry(&["user:1"]), Duration::from_secs(60), fresh)
                        .await;
                    assert!(matches!(cache.get("GET /users/1").await, Lookup::Hit(_)));
                }
            }
        )*};
    }

    cache_tests! {
        in_memory: InMemoryCache::new(),
        filesystem: FilesystemCache::new(fresh_path()),
    }

    #[tokio::test]
    async fn fails_closed_when_an_invalidation_fails() {
        let cache = InMemoryCache::new();
        let t = token(cache.get("k").await);
        cache
            .set("k".into(), entry(&["t"]), Duration::from_secs(60), t)
            .await;
        assert!(matches!(cache.get("k").await, Lookup::Hit(_)));

        // writing invalidations fails, while reads would still work
        cache
            .0
            .execute("ALTER TABLE cache_invalidated RENAME TO moved")
            .await;
        cache.invalidate(vec!["t".into()], None).await;
        // the stale entry isn't served, nor are new ones stored
        assert!(matches!(cache.get("k").await, Lookup::Miss(_)));
        cache
            .set("k2".into(), entry(&[]), Duration::from_secs(60), 0)
            .await;

        // once the database works again, the invalidation goes through first
        cache
            .0
            .execute("ALTER TABLE moved RENAME TO cache_invalidated")
            .await;
        let t = token(cache.get("k").await);
        assert!(t > 0);
        cache
            .set("k".into(), entry(&["t"]), Duration::from_secs(60), t)
            .await;
        assert!(matches!(cache.get("k").await, Lookup::Hit(_)));
        assert!(matches!(cache.get("k2").await, Lookup::Miss(_)));
    }

    #[tokio::test]
    async fn filesystem_cache_survives_restarts() {
        let path =
            std::env::temp_dir().join(format!("toapi-cache-restart-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        {
            let cache = FilesystemCache::new(&path);
            let t = token(cache.get("k").await);
            cache
                .set("k".into(), entry(&["t"]), Duration::from_secs(60), t)
                .await;
        }
        let cache = FilesystemCache::new(&path);
        assert!(matches!(cache.get("k").await, Lookup::Hit(_)));
        // the invalidation generation is persistent too
        cache.invalidate(vec!["t".into()], None).await;
        assert!(matches!(cache.get("k").await, Lookup::Miss(t) if t > 0));
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
    }
}
