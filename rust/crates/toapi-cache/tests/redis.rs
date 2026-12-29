#![cfg(feature = "redis")]

use std::{process::Stdio, time::Duration};

use bytes::Bytes;
use toapi_cache::RedisCache;
use toapi_core::{Cache, CacheEntry, Lookup};
use tokio::process::{Child, Command};

/// Uses `REDIS_URL`, or starts a `redis-server` on a free port. `None` if
/// there is neither, which skips the tests.
async fn redis() -> Option<(String, Option<Child>)> {
    if let Ok(url) = std::env::var("REDIS_URL") {
        return Some((url, None));
    }
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .ok()?
        .local_addr()
        .ok()?
        .port();
    let child = Command::new("redis-server")
        .args([
            "--port",
            &port.to_string(),
            "--save",
            "",
            "--appendonly",
            "no",
        ])
        .stdout(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .ok()?;
    for _ in 0..50 {
        if tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .is_ok()
        {
            return Some((format!("redis://127.0.0.1:{port}"), Some(child)));
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    None
}

fn entry(tags: &[&str]) -> CacheEntry {
    CacheEntry {
        body: Bytes::from_static(b"[]"),
        tags: tags.iter().map(|t| t.to_string()).collect(),
        expires_at: Some(123),
    }
}

fn token(lookup: Lookup) -> u64 {
    match lookup {
        Lookup::Miss(token) => token,
        Lookup::Hit(_) => panic!("expected a miss"),
    }
}

#[tokio::test]
async fn redis_cache() {
    let Some((url, _server)) = redis().await else {
        eprintln!("no Redis, skipping");
        return;
    };
    let cache = RedisCache::new(&url).unwrap();
    // a second process sharing the Redis
    let other = RedisCache::new(&url).unwrap();
    // the first stream is closed once the subscription is active (see the
    // test below); a stream opened after that gets the invalidations
    let mut early = other.subscribe();
    tokio::time::timeout(Duration::from_secs(5), early.recv())
        .await
        .expect("closed once Redis subscribed")
        .unwrap_err();
    let mut subscription = other.subscribe();

    let t = token(cache.get("GET /users").await);
    cache
        .set(
            "GET /users".into(),
            entry(&["users"]),
            Duration::from_secs(60),
            t,
        )
        .await;
    let Lookup::Hit(hit) = other.get("GET /users").await else {
        panic!("expected a hit through the other process");
    };
    assert_eq!(hit.body, Bytes::from_static(b"[]"));
    assert_eq!(hit.tags, vec!["users"]);
    assert_eq!(hit.expires_at, Some(123));

    // another tag is kept
    cache
        .set(
            "GET /posts".into(),
            entry(&["posts"]),
            Duration::from_secs(60),
            t,
        )
        .await;

    cache
        .invalidate(vec!["users".into()], Some("session".into()))
        .await;
    assert!(matches!(cache.get("GET /users").await, Lookup::Miss(_)));
    assert!(matches!(cache.get("GET /posts").await, Lookup::Hit(_)));
    let invalidation = tokio::time::timeout(Duration::from_secs(2), subscription.recv())
        .await
        .expect("invalidation reaches the other process")
        .unwrap();
    assert_eq!(invalidation.tags, vec!["users"]);
    assert_eq!(invalidation.origin.as_deref(), Some("session"));

    // a response older than the invalidation isn't stored
    cache
        .set(
            "GET /users".into(),
            entry(&["users"]),
            Duration::from_secs(60),
            t,
        )
        .await;
    assert!(matches!(cache.get("GET /users").await, Lookup::Miss(_)));

    // entries expire
    let t = token(cache.get("short").await);
    cache
        .set("short".into(), entry(&[]), Duration::from_millis(50), t)
        .await;
    assert!(matches!(cache.get("short").await, Lookup::Hit(_)));
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(matches!(cache.get("short").await, Lookup::Miss(_)));
}

#[tokio::test]
async fn replacing_an_entry_drops_its_old_tags() {
    let Some((url, _server)) = redis().await else {
        return;
    };
    let cache = RedisCache::new(&url).unwrap();
    let t = token(cache.get("k").await);
    cache
        .set("k".into(), entry(&["old"]), Duration::from_secs(60), t)
        .await;
    cache
        .set("k".into(), entry(&["new"]), Duration::from_secs(60), t)
        .await;
    cache.invalidate(vec!["old".into()], None).await;
    assert!(matches!(cache.get("k").await, Lookup::Hit(_)));
    cache.invalidate(vec!["new".into()], None).await;
    assert!(matches!(cache.get("k").await, Lookup::Miss(_)));
}

#[tokio::test]
async fn closes_streams_opened_before_the_subscription_is_active() {
    let Some((url, _server)) = redis().await else {
        return;
    };
    let cache = RedisCache::new(&url).unwrap();
    // may have missed invalidations: closed, so the client reconnects
    let mut early = cache.subscribe();
    let closed = tokio::time::timeout(Duration::from_secs(2), early.recv())
        .await
        .expect("the early stream is closed once Redis subscribed");
    assert!(closed.is_err());
    // a stream opened afterwards receives them
    let mut late = cache.subscribe();
    cache.invalidate(vec!["t".into()], None).await;
    let invalidation = tokio::time::timeout(Duration::from_secs(2), late.recv())
        .await
        .expect("invalidation arrives")
        .unwrap();
    assert_eq!(invalidation.tags, vec!["t"]);
}
