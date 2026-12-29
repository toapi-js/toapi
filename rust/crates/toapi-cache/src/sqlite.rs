//! The SQLite store behind `InMemoryCache` and `FilesystemCache`.
//!
//! Invalidations are tracked with a generation counter in the database,
//! like the in-process caches of old: `get` returns the current generation
//! as its token, and `set` refuses responses whose tags were invalidated
//! after it. Writers run in `BEGIN IMMEDIATE` transactions, so a check and
//! the write it guards can't be interleaved with an invalidation, even
//! from another process sharing the file.

use std::{
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use sqlx::{
    Row, SqlitePool,
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
};
use toapi_core::{CacheEntry, Invalidation, Lookup};
use tokio::sync::{OnceCell, broadcast};

/// How often tags invalidated long ago are forgotten. A response whose
/// lookup is older than the previous pruning isn't stored (see `set`), so
/// handlers can take up to this long and still have their responses cached.
const PRUNE_INTERVAL: Duration = Duration::from_secs(60);

const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS cache_entries (
        key TEXT PRIMARY KEY,
        body BLOB NOT NULL,
        tags TEXT NOT NULL,
        client_expires_at INTEGER,
        expires_at INTEGER NOT NULL
    );
    CREATE INDEX IF NOT EXISTS cache_entries_expires_at ON cache_entries (expires_at);
    CREATE TABLE IF NOT EXISTS cache_tags (
        key TEXT NOT NULL REFERENCES cache_entries(key) ON DELETE CASCADE,
        tag TEXT NOT NULL,
        UNIQUE (key, tag)
    );
    CREATE INDEX IF NOT EXISTS cache_tags_tag ON cache_tags (tag);
    -- the generation at which each tag was last invalidated, since the
    -- previous pruning
    CREATE TABLE IF NOT EXISTS cache_invalidated (
        tag TEXT PRIMARY KEY,
        generation INTEGER NOT NULL
    );
    -- tags invalidated at or before forgotten_up_to were forgotten, so
    -- responses to lookups older than it can't be checked and aren't stored
    CREATE TABLE IF NOT EXISTS cache_meta (
        id INTEGER PRIMARY KEY CHECK (id = 0),
        generation INTEGER NOT NULL,
        forgotten_up_to INTEGER NOT NULL
    );
    INSERT OR IGNORE INTO cache_meta (id, generation, forgotten_up_to) VALUES (0, 0, 0);
";

/// When the invalidations were last pruned.
struct Pruned {
    at: Instant,
    /// The generation at that time: the next pruning forgets the tags
    /// invalidated at or before it.
    generation: i64,
}

pub(crate) struct SqliteCache {
    options: SqliteConnectOptions,
    max_connections: u32,
    // connected on first use, so the constructors don't need a runtime
    pool: OnceCell<Result<SqlitePool, String>>,
    pruned: Mutex<Option<Pruned>>,
    /// Tags whose invalidation failed (the database was locked or gone).
    /// Until they're invalidated, the cache serves and stores nothing.
    /// Held while they are retried, so no lookup slips past the retry.
    pending: tokio::sync::Mutex<Vec<String>>,
    prune_interval: Mutex<Duration>,
    /// Counts stores, to drop expired entries every now and then.
    stores: AtomicU64,
    sender: broadcast::Sender<Invalidation>,
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

fn json_tags(tags: &[String]) -> String {
    serde_json::to_string(tags).expect("strings serialize")
}

impl SqliteCache {
    pub(crate) fn new(
        options: SqliteConnectOptions,
        max_connections: u32,
        capacity: usize,
    ) -> Self {
        SqliteCache {
            options,
            max_connections,
            pool: OnceCell::new(),
            pruned: Mutex::new(None),
            pending: tokio::sync::Mutex::new(Vec::new()),
            prune_interval: Mutex::new(PRUNE_INTERVAL),
            stores: AtomicU64::new(0),
            sender: broadcast::channel(capacity).0,
        }
    }

    #[cfg(test)]
    pub(crate) fn set_prune_interval(&self, interval: Duration) {
        *self.prune_interval.lock().unwrap() = interval;
    }

    #[cfg(test)]
    pub(crate) async fn execute(&self, sql: &str) {
        sqlx::raw_sql(sql)
            .execute(self.pool().await.unwrap())
            .await
            .unwrap();
    }

    #[cfg(test)]
    pub(crate) async fn remembered_invalidations(&self) -> i64 {
        let pool = self.pool().await.unwrap();
        sqlx::query_scalar("SELECT COUNT(*) FROM cache_invalidated")
            .fetch_one(pool)
            .await
            .unwrap()
    }

    async fn pool(&self) -> Result<&SqlitePool, String> {
        self.pool
            .get_or_init(|| async {
                let pool = SqlitePoolOptions::new()
                    .max_connections(self.max_connections)
                    // an in-memory database lives as long as its connection
                    .idle_timeout(None)
                    .max_lifetime(None)
                    .connect_with(self.options.clone())
                    .await
                    .map_err(|e| e.to_string())?;
                sqlx::raw_sql(SCHEMA)
                    .execute(&pool)
                    .await
                    .map_err(|e| e.to_string())?;
                Ok(pool)
            })
            .await
            .as_ref()
            .map_err(Clone::clone)
    }

    pub(crate) fn subscribe(&self) -> broadcast::Receiver<Invalidation> {
        self.sender.subscribe()
    }

    /// Retries failed invalidations. False while some are still failing, so
    /// the cache fails closed instead of serving entries it was told to drop.
    async fn flush_pending(&self) -> bool {
        // other callers wait here for the retry, then see its result
        let mut pending = self.pending.lock().await;
        if pending.is_empty() {
            return true;
        }
        match self.try_invalidate(&pending).await {
            Ok(()) => {
                pending.clear();
                true
            }
            Err(error) => {
                eprintln!("toapi-cache: invalidation still failing: {error}");
                false
            }
        }
    }

    pub(crate) async fn get(&self, key: &str) -> Lookup {
        if !self.flush_pending().await {
            return Lookup::Miss(0);
        }
        match self.try_get(key).await {
            Ok(lookup) => lookup,
            Err(error) => {
                eprintln!("toapi-cache: lookup failed: {error}");
                // token 0: a response to this lookup is only stored if
                // nothing was ever invalidated
                Lookup::Miss(0)
            }
        }
    }

    async fn try_get(&self, key: &str) -> Result<Lookup, String> {
        let pool = self.pool().await?;
        let e = |e: sqlx::Error| e.to_string();
        // read the generation first: an invalidation after this point must
        // keep the response of this lookup from being stored
        let generation: i64 = sqlx::query_scalar("SELECT generation FROM cache_meta WHERE id = 0")
            .fetch_one(pool)
            .await
            .map_err(e)?;
        let row = sqlx::query(
            "SELECT body, tags, client_expires_at FROM cache_entries
             WHERE key = ? AND expires_at > ?",
        )
        .bind(key)
        .bind(now_millis())
        .fetch_optional(pool)
        .await
        .map_err(e)?;
        let Some(row) = row else {
            return Ok(Lookup::Miss(generation as u64));
        };
        let tags: String = row.get("tags");
        let client_expires_at: Option<i64> = row.get("client_expires_at");
        Ok(Lookup::Hit(CacheEntry {
            body: row.get::<Vec<u8>, _>("body").into(),
            tags: serde_json::from_str(&tags).map_err(|e| e.to_string())?,
            expires_at: client_expires_at.map(|t| t as u64),
        }))
    }

    pub(crate) async fn set(&self, key: String, entry: CacheEntry, ttl: Duration, token: u64) {
        if !self.flush_pending().await {
            return;
        }
        if let Err(error) = self.try_set(key, entry, ttl, token).await {
            eprintln!("toapi-cache: store failed: {error}");
        }
        self.prune().await;
    }

    async fn try_set(
        &self,
        key: String,
        entry: CacheEntry,
        ttl: Duration,
        token: u64,
    ) -> Result<(), String> {
        let pool = self.pool().await?;
        let e = |e: sqlx::Error| e.to_string();
        let token = token as i64;
        let tags = json_tags(&entry.tags);
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.map_err(e)?;

        let forgotten_up_to: i64 =
            sqlx::query_scalar("SELECT forgotten_up_to FROM cache_meta WHERE id = 0")
                .fetch_one(&mut *tx)
                .await
                .map_err(e)?;
        let invalidated: bool = sqlx::query_scalar(
            "SELECT EXISTS (
                SELECT 1 FROM cache_invalidated
                WHERE generation > ? AND tag IN (SELECT value FROM json_each(?))
            )",
        )
        .bind(token)
        .bind(&tags)
        .fetch_one(&mut *tx)
        .await
        .map_err(e)?;
        if token < forgotten_up_to || invalidated {
            return tx.rollback().await.map_err(e);
        }

        // replacing an entry cascades to its old tags
        sqlx::query(
            "INSERT OR REPLACE INTO cache_entries (key, body, tags, client_expires_at, expires_at)
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(&key)
        .bind(entry.body.as_ref())
        .bind(&tags)
        .bind(entry.expires_at.map(|t| t as i64))
        .bind(now_millis().saturating_add(ttl.as_millis().min(i64::MAX as u128 / 2) as i64))
        .execute(&mut *tx)
        .await
        .map_err(e)?;
        sqlx::query(
            "INSERT OR IGNORE INTO cache_tags (key, tag)
             SELECT ?, value FROM json_each(?)",
        )
        .bind(&key)
        .bind(&tags)
        .execute(&mut *tx)
        .await
        .map_err(e)?;
        tx.commit().await.map_err(e)?;

        if self.stores.fetch_add(1, Ordering::Relaxed) % 256 == 255 {
            sqlx::query("DELETE FROM cache_entries WHERE expires_at <= ?")
                .bind(now_millis())
                .execute(pool)
                .await
                .map_err(e)?;
        }
        Ok(())
    }

    pub(crate) async fn invalidate(&self, tags: Vec<String>, origin: Option<String>) {
        if let Err(error) = self.try_invalidate(&tags).await {
            // fail closed: nothing is served or stored until it succeeds
            eprintln!("toapi-cache: invalidation failed, will retry: {error}");
            self.pending.lock().await.extend(tags.iter().cloned());
        }
        // no receivers is fine: nobody is listening
        let _ = self.sender.send(Invalidation { tags, origin });
        self.prune().await;
    }

    async fn try_invalidate(&self, tags: &[String]) -> Result<(), String> {
        let pool = self.pool().await?;
        let e = |e: sqlx::Error| e.to_string();
        let tags = json_tags(tags);
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.map_err(e)?;
        let generation: i64 = sqlx::query_scalar(
            "UPDATE cache_meta SET generation = generation + 1 WHERE id = 0 RETURNING generation",
        )
        .fetch_one(&mut *tx)
        .await
        .map_err(e)?;
        sqlx::query(
            "INSERT OR REPLACE INTO cache_invalidated (tag, generation)
             SELECT value, ? FROM json_each(?)",
        )
        .bind(generation)
        .bind(&tags)
        .execute(&mut *tx)
        .await
        .map_err(e)?;
        sqlx::query(
            "DELETE FROM cache_entries WHERE key IN
             (SELECT key FROM cache_tags WHERE tag IN (SELECT value FROM json_each(?)))",
        )
        .bind(&tags)
        .execute(&mut *tx)
        .await
        .map_err(e)?;
        tx.commit().await.map_err(e)
    }

    /// Forgets the tags invalidated before the previous pruning, so
    /// `cache_invalidated` doesn't grow with every tag ever invalidated,
    /// and drops expired entries.
    async fn prune(&self) {
        let cutoff = {
            let interval = *self.prune_interval.lock().unwrap();
            let pruned = self.pruned.lock().unwrap();
            match &*pruned {
                Some(p) if p.at.elapsed() < interval => return,
                // the first call only remembers the generation
                Some(p) => Some(p.generation),
                None => None,
            }
        };
        if let Err(error) = self.try_prune(cutoff).await {
            eprintln!("toapi-cache: pruning failed: {error}");
        }
    }

    async fn try_prune(&self, cutoff: Option<i64>) -> Result<(), String> {
        let pool = self.pool().await?;
        let e = |e: sqlx::Error| e.to_string();
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.map_err(e)?;
        if let Some(cutoff) = cutoff {
            // first, so a concurrent `set` doesn't miss a tag being forgotten
            sqlx::query("UPDATE cache_meta SET forgotten_up_to = MAX(forgotten_up_to, ?)")
                .bind(cutoff)
                .execute(&mut *tx)
                .await
                .map_err(e)?;
            sqlx::query("DELETE FROM cache_invalidated WHERE generation <= ?")
                .bind(cutoff)
                .execute(&mut *tx)
                .await
                .map_err(e)?;
        }
        sqlx::query("DELETE FROM cache_entries WHERE expires_at <= ?")
            .bind(now_millis())
            .execute(&mut *tx)
            .await
            .map_err(e)?;
        let generation: i64 = sqlx::query_scalar("SELECT generation FROM cache_meta WHERE id = 0")
            .fetch_one(&mut *tx)
            .await
            .map_err(e)?;
        tx.commit().await.map_err(e)?;
        *self.pruned.lock().unwrap() = Some(Pruned {
            at: Instant::now(),
            generation,
        });
        Ok(())
    }
}
