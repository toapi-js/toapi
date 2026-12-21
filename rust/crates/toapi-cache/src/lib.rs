//! Server-side response caches for Toapi: implementations of
//! [`toapi_core::Cache`] to pass to `Api::cache`.
//!
//! ```ignore
//! Api::new("Users", "1.0.0").cache(Arc::new(InMemoryCache::new()))
//! ```

use std::{
    collections::HashSet,
    future::ready,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering, fence},
    },
    time::{Duration, Instant},
};

use dashmap::DashMap;
use toapi_core::{BoxFuture, Cache, CacheEntry, Invalidation, Lookup};
use tokio::sync::broadcast;

/// How often tags invalidated long ago are forgotten. A response whose
/// lookup is older than the previous pruning isn't stored (see `set`), so
/// handlers can take up to this long and still have their responses cached.
const PRUNE_INTERVAL: Duration = Duration::from_secs(60);

/// The default [`InMemoryCache::max_entry_size`]: 1 MiB, the item size limit
/// memcached uses, and the TypeScript caches' default.
pub const DEFAULT_MAX_ENTRY_SIZE: usize = 1024 * 1024;

struct Stored {
    entry: CacheEntry,
    expires: Instant,
}

/// When `invalidated_at` was last pruned.
struct Pruned {
    at: Instant,
    /// The generation at that time: the next pruning forgets the tags
    /// invalidated at or before it.
    generation: u64,
}

/// A [`Cache`] that keeps responses in memory, for a single server process.
pub struct InMemoryCache {
    entries: DashMap<String, Stored>,
    /// The generation at which each tag was last invalidated, since the
    /// previous pruning.
    invalidated_at: DashMap<String, u64>,
    /// Incremented by every invalidation; lookups return it as their token.
    generation: AtomicU64,
    /// Tags invalidated at or before this generation were forgotten, so
    /// responses to lookups older than it can't be checked and aren't stored.
    forgotten_up_to: AtomicU64,
    pruned: Mutex<Pruned>,
    prune_interval: Duration,
    /// Counts stores, to drop expired entries every now and then.
    stores: AtomicU64,
    max_entry_size: usize,
    sender: broadcast::Sender<Invalidation>,
}

impl InMemoryCache {
    pub fn new() -> Self {
        Self::with_capacity(1024)
    }

    /// `capacity` is how many invalidations a slow stream may fall behind
    /// before it is closed (the client then reconnects and drops its cache).
    pub fn with_capacity(capacity: usize) -> Self {
        InMemoryCache {
            entries: DashMap::new(),
            invalidated_at: DashMap::new(),
            generation: AtomicU64::new(0),
            forgotten_up_to: AtomicU64::new(0),
            pruned: Mutex::new(Pruned {
                at: Instant::now(),
                generation: 0,
            }),
            prune_interval: PRUNE_INTERVAL,
            stores: AtomicU64::new(0),
            max_entry_size: DEFAULT_MAX_ENTRY_SIZE,
            sender: broadcast::channel(capacity).0,
        }
    }

    /// The largest response body, in bytes, that is cached at all
    /// (default [`DEFAULT_MAX_ENTRY_SIZE`], 1 MiB). Larger responses are
    /// served as usual but not stored. `usize::MAX` disables the limit.
    pub fn max_entry_size(mut self, bytes: usize) -> Self {
        self.max_entry_size = bytes;
        self
    }

    /// Whether a response to the lookup that returned `token` may be stale:
    /// one of `tags` was invalidated since, or it's too old to tell.
    fn is_stale(&self, tags: &[String], token: u64) -> bool {
        token < self.forgotten_up_to.load(Ordering::SeqCst)
            || tags.iter().any(|tag| {
                self.invalidated_at
                    .get(tag)
                    .is_some_and(|generation| *generation > token)
            })
    }

    /// Forgets the tags invalidated before the previous pruning, so
    /// `invalidated_at` doesn't grow with every tag ever invalidated.
    fn prune(&self) {
        let Ok(mut pruned) = self.pruned.try_lock() else {
            return;
        };
        if pruned.at.elapsed() < self.prune_interval {
            return;
        }
        let cutoff = pruned.generation;
        // first, so a concurrent `set` doesn't miss a tag being forgotten
        self.forgotten_up_to.fetch_max(cutoff, Ordering::SeqCst);
        self.invalidated_at
            .retain(|_, generation| *generation > cutoff);
        *pruned = Pruned {
            at: Instant::now(),
            generation: self.generation.load(Ordering::SeqCst),
        };
    }
}

impl Default for InMemoryCache {
    fn default() -> Self {
        Self::new()
    }
}

impl Cache for InMemoryCache {
    fn get<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Lookup> {
        // read the generation first: an invalidation after this point must
        // keep the response of this lookup from being stored
        let token = self.generation.load(Ordering::SeqCst);
        let now = Instant::now();
        // the read reference must be dropped before removing from the same
        // shard, or `remove_if` deadlocks on it
        let hit = self
            .entries
            .get(key)
            .map(|stored| (stored.expires > now).then(|| stored.entry.clone()));
        let lookup = match hit {
            Some(Some(entry)) => Lookup::Hit(entry),
            Some(None) => {
                self.entries
                    .remove_if(key, |_, stored| stored.expires <= now);
                Lookup::Miss(token)
            }
            None => Lookup::Miss(token),
        };
        Box::pin(ready(lookup))
    }

    fn set(&self, key: String, entry: CacheEntry, ttl: Duration, token: u64) -> BoxFuture<'_, ()> {
        self.prune();
        if entry.body.len() <= self.max_entry_size && !self.is_stale(&entry.tags, token) {
            let tags = entry.tags.clone();
            self.entries.insert(
                key.clone(),
                Stored {
                    entry,
                    expires: Instant::now() + ttl,
                },
            );
            // An invalidation may have run entirely between the check above
            // and the insert, missing the entry. It records its tags before
            // deleting entries, and this inserts before checking again, so
            // one of the two sees the other.
            fence(Ordering::SeqCst);
            if self.is_stale(&tags, token) {
                self.entries.remove_if(&key, |_, stored| {
                    stored.entry.tags.iter().any(|tag| tags.contains(tag))
                });
            }
        }
        if self.stores.fetch_add(1, Ordering::Relaxed) % 256 == 255 {
            let now = Instant::now();
            self.entries.retain(|_, stored| stored.expires > now);
        }
        Box::pin(ready(()))
    }

    fn invalidate(&self, tags: Vec<String>, origin: Option<String>) -> BoxFuture<'_, ()> {
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        for tag in &tags {
            self.invalidated_at.insert(tag.clone(), generation);
        }
        fence(Ordering::SeqCst);
        let invalidated: HashSet<&String> = tags.iter().collect();
        self.entries.retain(|_, stored| {
            !stored
                .entry
                .tags
                .iter()
                .any(|tag| invalidated.contains(tag))
        });
        // no receivers is fine: nobody is listening
        let _ = self.sender.send(Invalidation { tags, origin });
        self.prune();
        Box::pin(ready(()))
    }

    fn subscribe(&self) -> broadcast::Receiver<Invalidation> {
        self.sender.subscribe()
    }

    fn max_entry_size(&self) -> Option<usize> {
        Some(self.max_entry_size)
    }
}

#[cfg(test)]
mod tests {
    use bytes::Bytes;

    use super::*;

    fn entry(tags: &[&str]) -> CacheEntry {
        CacheEntry {
            body: Bytes::from_static(b"[]"),
            content_type: "application/json".into(),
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

    #[tokio::test]
    async fn stores_and_invalidates() {
        let cache = InMemoryCache::new();
        let mut subscription = cache.subscribe();
        let t = token(cache.get("GET /users").await);
        cache
            .set(
                "GET /users".into(),
                entry(&["users"]),
                Duration::from_secs(60),
                t,
            )
            .await;
        assert!(matches!(cache.get("GET /users").await, Lookup::Hit(_)));

        cache
            .invalidate(vec!["users".into()], Some("session".into()))
            .await;
        assert!(matches!(cache.get("GET /users").await, Lookup::Miss(_)));
        let invalidation = subscription.recv().await.unwrap();
        assert_eq!(invalidation.tags, vec!["users"]);
        assert_eq!(invalidation.origin.as_deref(), Some("session"));
    }

    #[tokio::test]
    async fn skips_responses_older_than_an_invalidation() {
        let cache = InMemoryCache::new();
        let t = token(cache.get("GET /users").await);
        // the handler runs, then a mutation invalidates the tag
        cache.invalidate(vec!["users".into()], None).await;
        cache
            .set(
                "GET /users".into(),
                entry(&["users"]),
                Duration::from_secs(60),
                t,
            )
            .await;
        assert!(matches!(cache.get("GET /users").await, Lookup::Miss(_)));

        // responses for other tags are stored
        cache
            .set(
                "GET /posts".into(),
                entry(&["posts"]),
                Duration::from_secs(60),
                t,
            )
            .await;
        assert!(matches!(cache.get("GET /posts").await, Lookup::Hit(_)));
    }

    #[tokio::test]
    async fn expires_entries() {
        let cache = InMemoryCache::new();
        let t = token(cache.get("GET /users").await);
        cache
            .set(
                "GET /users".into(),
                entry(&[]),
                Duration::from_millis(20),
                t,
            )
            .await;
        assert!(matches!(cache.get("GET /users").await, Lookup::Hit(_)));
        tokio::time::sleep(Duration::from_millis(40)).await;
        assert!(matches!(cache.get("GET /users").await, Lookup::Miss(_)));
    }

    #[tokio::test]
    async fn forgets_old_invalidations() {
        let mut cache = InMemoryCache::new();
        cache.prune_interval = Duration::ZERO;
        let old = token(cache.get("GET /users").await);
        cache.invalidate(vec!["user:1".into()], None).await;
        cache.invalidate(vec!["user:2".into()], None).await;
        // the first pruning remembers the generation, the second forgets
        // the tags invalidated before it
        cache.invalidate(vec!["user:3".into()], None).await;
        assert!(cache.invalidated_at.len() < 3);

        // a lookup from before the forgotten invalidations isn't stored,
        // even for tags it can no longer check
        cache
            .set(
                "GET /users/1".into(),
                entry(&["user:1"]),
                Duration::from_secs(60),
                old,
            )
            .await;
        assert!(matches!(cache.get("GET /users/1").await, Lookup::Miss(_)));

        // a fresh lookup is
        let fresh = token(cache.get("GET /users/1").await);
        cache
            .set(
                "GET /users/1".into(),
                entry(&["user:1"]),
                Duration::from_secs(60),
                fresh,
            )
            .await;
        assert!(matches!(cache.get("GET /users/1").await, Lookup::Hit(_)));
    }

    #[tokio::test]
    async fn skips_entries_past_max_entry_size() {
        let cache = InMemoryCache::new().max_entry_size(2);
        assert_eq!(Cache::max_entry_size(&cache), Some(2));
        let t = token(cache.get("GET /users").await);
        // `entry` has the two byte body `[]`
        cache
            .set("GET /users".into(), entry(&[]), Duration::from_secs(60), t)
            .await;
        assert!(matches!(cache.get("GET /users").await, Lookup::Hit(_)));

        let cache = InMemoryCache::new().max_entry_size(1);
        let t = token(cache.get("GET /users").await);
        cache
            .set("GET /users".into(), entry(&[]), Duration::from_secs(60), t)
            .await;
        assert!(matches!(cache.get("GET /users").await, Lookup::Miss(_)));
    }
}
