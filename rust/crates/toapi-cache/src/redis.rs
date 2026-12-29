//! A [`Cache`] in Redis, for several server processes.
//!
//! Entries are hashes that Redis expires itself; every tag has a set of the
//! keys carrying it. Invalidations are published on a channel and handed to
//! every process's invalidation streams. The generation protocol of
//! [`Cache::set`] is kept in Redis (see `sqlite.rs` for how it works), with
//! each check and the write it guards in one Lua script, so scripts that
//! touch keys they compute need a single Redis node (no cluster).

use std::{
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};

use futures::StreamExt;
use redis::{AsyncCommands, Client, Script, aio::ConnectionManager};
use serde_json::{Value, json};
use toapi_core::{BoxFuture, Cache, CacheEntry, Invalidation, Lookup};
use tokio::sync::{OnceCell, broadcast};

const CAPACITY: usize = 1024;

const PRUNE_INTERVAL: Duration = Duration::from_secs(60);

const SET: &str = r#"
local prefix, token = ARGV[1], tonumber(ARGV[2])
local forgotten = tonumber(redis.call('GET', prefix .. 'forgotten') or '0')
if token < forgotten then return 0 end
local tags = cjson.decode(ARGV[5])
for _, tag in ipairs(tags) do
  local g = redis.call('HGET', prefix .. 'invalidated', tag)
  if g and tonumber(g) > token then return 0 end
end
local ttl = tonumber(ARGV[3])
-- drop the key from the tag sets of the entry being replaced
local old = redis.call('HGET', KEYS[1], 'tags')
if old then
  for _, tag in ipairs(cjson.decode(old)) do
    redis.call('SREM', prefix .. 'tag:' .. tag, ARGV[7])
  end
end
redis.call('DEL', KEYS[1])
redis.call('HSET', KEYS[1], 'body', ARGV[4], 'tags', ARGV[5], 'expires_at', ARGV[6])
redis.call('PEXPIRE', KEYS[1], ttl)
for _, tag in ipairs(tags) do
  local set = prefix .. 'tag:' .. tag
  redis.call('SADD', set, ARGV[7])
  -- the set lives as long as its longest-lived entry
  if redis.call('PTTL', set) < ttl then redis.call('PEXPIRE', set, ttl) end
end
return 1
"#;

const INVALIDATE: &str = r#"
local prefix = ARGV[1]
local generation = redis.call('INCR', prefix .. 'generation')
for i = 3, #ARGV do
  local set = prefix .. 'tag:' .. ARGV[i]
  redis.call('HSET', prefix .. 'invalidated', ARGV[i], generation)
  for _, key in ipairs(redis.call('SMEMBERS', set)) do
    redis.call('DEL', prefix .. 'entry:' .. key)
  end
  redis.call('DEL', set)
end
redis.call('PUBLISH', prefix .. 'invalidations', ARGV[2])
return generation
"#;

const PRUNE: &str = r#"
local prefix, cutoff = ARGV[1], tonumber(ARGV[2])
local forgotten = tonumber(redis.call('GET', prefix .. 'forgotten') or '0')
if cutoff > forgotten then redis.call('SET', prefix .. 'forgotten', cutoff) end
local all = redis.call('HGETALL', prefix .. 'invalidated')
for i = 1, #all, 2 do
  if tonumber(all[i + 1]) <= cutoff then redis.call('HDEL', prefix .. 'invalidated', all[i]) end
end
return tonumber(redis.call('GET', prefix .. 'generation') or '0')
"#;

struct Pruned {
    at: Instant,
    generation: i64,
}

struct Inner {
    client: Client,
    prefix: String,
    connection: OnceCell<ConnectionManager>,
    set: Script,
    invalidate: Script,
    prune: Script,
    pruned: Mutex<Option<Pruned>>,
    /// Tags whose invalidation failed. Until they're invalidated, the
    /// cache serves and stores nothing.
    pending: tokio::sync::Mutex<Vec<Invalidation>>,
    /// Replaced (closing every stream) whenever invalidations may have been
    /// missed: see `discontinuity`.
    sender: Mutex<broadcast::Sender<Invalidation>>,
    listening: Mutex<bool>,
}

/// A [`Cache`] in Redis. Cloning isn't needed: share it in an `Arc`.
pub struct RedisCache(Arc<Inner>);

impl RedisCache {
    /// Connects lazily to `url`, like `redis://localhost:6379`.
    pub fn new(url: &str) -> redis::RedisResult<Self> {
        Self::with_prefix(url, "toapi:")
    }

    /// Prefixes all keys and the invalidation channel, to share a Redis
    /// between applications.
    pub fn with_prefix(url: &str, prefix: &str) -> redis::RedisResult<Self> {
        Ok(RedisCache(Arc::new(Inner {
            client: Client::open(url)?,
            prefix: prefix.to_string(),
            connection: OnceCell::new(),
            set: Script::new(SET),
            invalidate: Script::new(INVALIDATE),
            prune: Script::new(PRUNE),
            pruned: Mutex::new(None),
            pending: tokio::sync::Mutex::new(Vec::new()),
            sender: Mutex::new(broadcast::channel(CAPACITY).0),
            listening: Mutex::new(false),
        })))
    }
}

impl Inner {
    async fn connection(&self) -> redis::RedisResult<ConnectionManager> {
        self.connection
            .get_or_try_init(|| ConnectionManager::new(self.client.clone()))
            .await
            .cloned()
    }

    /// Retries failed invalidations. False while some are still failing, so
    /// the cache fails closed instead of serving entries it was told to drop.
    async fn flush_pending(&self) -> bool {
        // other callers wait here for the retry, then see its result
        let mut pending = self.pending.lock().await;
        if pending.is_empty() {
            return true;
        }
        // each keeps the origin it was made with
        while let Some(invalidation) = pending.first() {
            if let Err(error) = self
                .try_invalidate(&invalidation.tags, &invalidation.origin)
                .await
            {
                eprintln!("toapi-cache: invalidation still failing: {error}");
                return false;
            }
            pending.remove(0);
        }
        true
    }

    /// Closes the invalidation streams, whose clients then reconnect and
    /// drop their caches. Redis Pub/Sub doesn't replay, so this is how
    /// invalidations missed before the subscription was active or while it
    /// was down are made up for.
    fn discontinuity(&self) {
        *self.sender.lock().unwrap() = broadcast::channel(CAPACITY).0;
    }

    fn send(&self, invalidation: Invalidation) {
        // no receivers is fine: nobody is listening
        let _ = self.sender.lock().unwrap().send(invalidation);
    }

    fn entry_key(&self, key: &str) -> String {
        format!("{}entry:{key}", self.prefix)
    }

    async fn try_get(&self, key: &str) -> redis::RedisResult<Lookup> {
        let mut connection = self.connection().await?;
        // read the generation first: an invalidation after this point must
        // keep the response of this lookup from being stored
        let generation: Option<u64> = connection.get(format!("{}generation", self.prefix)).await?;
        let token = generation.unwrap_or(0);
        let (body, tags, expires_at): (Option<Vec<u8>>, Option<String>, Option<String>) =
            redis::cmd("HMGET")
                .arg(self.entry_key(key))
                .arg(&["body", "tags", "expires_at"])
                .query_async(&mut connection)
                .await?;
        let (Some(body), Some(tags)) = (body, tags) else {
            return Ok(Lookup::Miss(token));
        };
        Ok(Lookup::Hit(CacheEntry {
            body: body.into(),
            tags: serde_json::from_str(&tags).unwrap_or_default(),
            expires_at: expires_at.and_then(|t| t.parse().ok()),
        }))
    }

    async fn try_set(
        &self,
        key: String,
        entry: CacheEntry,
        ttl: Duration,
        token: u64,
    ) -> redis::RedisResult<()> {
        let mut connection = self.connection().await?;
        let tags = serde_json::to_string(&entry.tags).expect("strings serialize");
        let ttl_ms = (ttl.as_millis() as u64).max(1);
        let _: i64 = self
            .set
            .key(self.entry_key(&key))
            .arg(&self.prefix)
            .arg(token)
            .arg(ttl_ms)
            .arg(entry.body.as_ref())
            .arg(tags)
            .arg(entry.expires_at.map(|t| t.to_string()).unwrap_or_default())
            .arg(&key)
            .invoke_async(&mut connection)
            .await?;
        Ok(())
    }

    async fn try_invalidate(
        &self,
        tags: &[String],
        origin: &Option<String>,
    ) -> redis::RedisResult<()> {
        let mut connection = self.connection().await?;
        let message = json!({ "tags": tags, "origin": origin }).to_string();
        let mut invocation = self.invalidate.prepare_invoke();
        invocation.arg(&self.prefix).arg(message);
        for tag in tags {
            invocation.arg(tag);
        }
        let _: i64 = invocation.invoke_async(&mut connection).await?;
        Ok(())
    }

    /// Forgets the tags invalidated before the previous pruning, so the
    /// `invalidated` hash doesn't grow with every tag ever invalidated.
    async fn prune(&self) {
        let cutoff = {
            let pruned = self.pruned.lock().unwrap();
            match &*pruned {
                Some(p) if p.at.elapsed() < PRUNE_INTERVAL => return,
                Some(p) => p.generation,
                None => 0,
            }
        };
        let result: redis::RedisResult<i64> = async {
            let mut connection = self.connection().await?;
            self.prune
                .arg(&self.prefix)
                .arg(cutoff)
                .invoke_async(&mut connection)
                .await
        }
        .await;
        match result {
            Ok(generation) => {
                *self.pruned.lock().unwrap() = Some(Pruned {
                    at: Instant::now(),
                    generation,
                })
            }
            Err(error) => eprintln!("toapi-cache: pruning failed: {error}"),
        }
    }

    /// Forwards the invalidations other processes (and this one) publish to
    /// the local subscribers, reconnecting when the connection is lost.
    async fn listen(this: Weak<Inner>) {
        loop {
            let Some(inner) = this.upgrade() else { return };
            let channel = format!("{}invalidations", inner.prefix);
            let client = inner.client.clone();
            drop(inner);
            let result: redis::RedisResult<()> = async {
                let mut pubsub = client.get_async_pubsub().await?;
                pubsub.subscribe(&channel).await?;
                // active now: streams opened earlier, or before the last
                // connection was lost, may have missed invalidations
                if let Some(inner) = this.upgrade() {
                    inner.discontinuity();
                }
                let mut messages = pubsub.on_message();
                loop {
                    let message =
                        match tokio::time::timeout(Duration::from_secs(5), messages.next()).await {
                            Ok(message) => message,
                            Err(_) => {
                                // nothing for a while: stop if the cache is gone
                                if this.strong_count() == 0 {
                                    return Ok(());
                                }
                                continue;
                            }
                        };
                    let Some(message) = message else {
                        return Ok(());
                    };
                    let Some(inner) = this.upgrade() else {
                        return Ok(());
                    };
                    let payload: String = message.get_payload()?;
                    if let Ok(value) = serde_json::from_str::<Value>(&payload) {
                        let tags = value["tags"]
                            .as_array()
                            .map(|t| {
                                t.iter()
                                    .filter_map(|t| t.as_str().map(String::from))
                                    .collect()
                            })
                            .unwrap_or_default();
                        let origin = value["origin"].as_str().map(String::from);
                        inner.send(Invalidation { tags, origin });
                    }
                }
            }
            .await;
            if let Err(error) = result {
                eprintln!("toapi-cache: invalidation subscription lost: {error}");
            }
            if this.strong_count() == 0 {
                return;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }
}

impl Cache for RedisCache {
    fn get<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Lookup> {
        Box::pin(async move {
            if !self.0.flush_pending().await {
                return Lookup::Miss(0);
            }
            match self.0.try_get(key).await {
                Ok(lookup) => lookup,
                Err(error) => {
                    eprintln!("toapi-cache: lookup failed: {error}");
                    // token 0: only stored if nothing was ever invalidated
                    Lookup::Miss(0)
                }
            }
        })
    }

    fn set(&self, key: String, entry: CacheEntry, ttl: Duration, token: u64) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            if !self.0.flush_pending().await {
                return;
            }
            if let Err(error) = self.0.try_set(key, entry, ttl, token).await {
                eprintln!("toapi-cache: store failed: {error}");
            }
            self.0.prune().await;
        })
    }

    fn invalidate(&self, tags: Vec<String>, origin: Option<String>) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            if let Err(error) = self.0.try_invalidate(&tags, &origin).await {
                // fail closed: nothing is served or stored until it succeeds
                eprintln!("toapi-cache: invalidation failed, will retry: {error}");
                self.0.pending.lock().await.push(Invalidation {
                    tags: tags.clone(),
                    origin: origin.clone(),
                });
                // keep this process's streams working without Redis
                self.0.send(Invalidation { tags, origin });
            }
            self.0.prune().await;
        })
    }

    fn subscribe(&self) -> broadcast::Receiver<Invalidation> {
        let receiver = self.0.sender.lock().unwrap().subscribe();
        let mut listening = self.0.listening.lock().unwrap();
        if !*listening {
            *listening = true;
            tokio::spawn(Inner::listen(Arc::downgrade(&self.0)));
        }
        receiver
    }
}
