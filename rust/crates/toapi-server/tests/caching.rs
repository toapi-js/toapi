//! The server-side response cache, driven through the router.

use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use axum::{
    Router,
    body::Body,
    extract::{FromRequestParts, Query, State},
    http::{HeaderMap, Request, StatusCode, request::Parts},
};
use serde::Deserialize;
use toapi_cache::InMemoryCache;
use toapi_server::{
    Api, Auth, Cached, HttpError, Invalidates, Ndjson, OperationInput, Public, get,
};
use tower::ServiceExt;

#[derive(Clone, Default)]
struct Calls(Arc<AtomicUsize>);

impl Calls {
    fn next(&self) -> usize {
        self.0.fetch_add(1, Ordering::SeqCst) + 1
    }

    fn count(&self) -> usize {
        self.0.load(Ordering::SeqCst)
    }
}

/// The `x-user` header: requests without one are rejected.
#[derive(Clone)]
struct User(String);

impl<S: Send + Sync> FromRequestParts<S> for User {
    type Rejection = HttpError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        parts
            .headers
            .get("x-user")
            .and_then(|v| v.to_str().ok())
            .map(|name| User(name.to_string()))
            .ok_or_else(HttpError::unauthorized)
    }
}

impl OperationInput for User {}

async fn tagged(_: Auth<Public>, State(calls): State<Calls>) -> Cached<usize> {
    Cached::new(calls.next()).tags(["counter"])
}

async fn untagged(_: Auth<Public>, State(calls): State<Calls>) -> Cached<usize> {
    Cached::new(calls.next())
}

async fn short_ttl(_: Auth<Public>, State(calls): State<Calls>) -> Cached<usize> {
    Cached::new(calls.next()).ttl(Duration::from_millis(100))
}

async fn failing(_: Auth<Public>, State(calls): State<Calls>) -> Result<Cached<usize>, HttpError> {
    calls.next();
    Err(HttpError::not_found())
}

async fn private(_: Auth<User>, State(calls): State<Calls>) -> Cached<usize> {
    Cached::new(calls.next()).tags(["counter"])
}

async fn me(auth: Auth<User>) -> Cached<String> {
    let User(name) = auth.into_inner();
    Cached::new(name)
}

async fn me_tagged(auth: Auth<User>, State(calls): State<Calls>) -> Cached<String> {
    calls.next();
    Cached::new(auth.0.clone()).tags(["me"])
}

#[derive(Deserialize, schemars::JsonSchema)]
struct Greeting {
    personal: Option<bool>,
}

/// Reads `Auth` only on some requests.
async fn greeting(
    auth: Auth<User>,
    State(calls): State<Calls>,
    Query(query): Query<Greeting>,
) -> Cached<String> {
    calls.next();
    let text = if query.personal.unwrap_or(false) {
        format!("hello {}", auth.0)
    } else {
        "hello".to_string()
    };
    Cached::new(text).tags(["greeting"])
}

async fn streamed(_: Auth<Public>, State(calls): State<Calls>) -> Cached<Ndjson<usize>> {
    let call = calls.next();
    Cached::new(Ndjson::new(futures::stream::iter([call, call * 10]))).tags(["counter"])
}

async fn broken_stream(_: Auth<Public>, State(calls): State<Calls>) -> Cached<Ndjson<usize>> {
    calls.next();
    let items = futures::stream::iter([Ok(1), Err(std::io::Error::other("lost the database"))]);
    Cached::new(Ndjson::try_new(items)).tags(["counter"])
}

async fn bump(_: Auth<Public>) -> Invalidates<()> {
    Invalidates::new(()).tags(["counter"])
}

fn router(calls: Calls) -> Router {
    router_with(calls, InMemoryCache::new())
}

fn router_with(calls: Calls, cache: InMemoryCache) -> Router {
    Api::new("Test", "1.0.0")
        .cache(Arc::new(cache))
        .route("/tagged", get(tagged).post(bump))
        .route("/untagged", get(untagged))
        .route("/ttl", get(short_ttl))
        .route("/failing", get(failing))
        .route("/private", get(private))
        .route("/me", get(me))
        .route("/me/tagged", get(me_tagged))
        .route("/greeting", get(greeting))
        .route("/stream", get(streamed))
        .route("/stream/broken", get(broken_stream))
        .into_router()
        .with_state(calls)
}

struct Reply {
    status: StatusCode,
    headers: HeaderMap,
    body: String,
}

async fn send(router: &Router, method: &str, uri: &str, user: Option<&str>) -> Reply {
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(user) = user {
        request = request.header("x-user", user);
    }
    let res = router
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let body = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    Reply {
        status,
        headers,
        body: String::from_utf8(body.to_vec()).unwrap(),
    }
}

#[tokio::test]
async fn tagged_responses_are_served_from_the_cache() {
    let calls = Calls::default();
    let router = router(calls.clone());

    let first = send(&router, "GET", "/tagged", None).await;
    let second = send(&router, "GET", "/tagged", None).await;
    assert_eq!(calls.count(), 1);
    assert_eq!((first.body.as_str(), second.body.as_str()), ("1", "1"));
    // the cached response carries its tags like the fresh one
    assert_eq!(second.headers["x-tapi-tags"], "counter");
    assert_eq!(second.headers["content-type"], "application/json");

    // the query string is part of the key
    assert_eq!(send(&router, "GET", "/tagged?page=2", None).await.body, "2");
}

#[tokio::test]
async fn responses_without_tags_or_ttl_are_never_cached() {
    let calls = Calls::default();
    let router = router(calls.clone());
    send(&router, "GET", "/untagged", None).await;
    send(&router, "GET", "/untagged", None).await;
    assert_eq!(calls.count(), 2);
}

#[tokio::test]
async fn errors_are_never_cached() {
    let calls = Calls::default();
    let router = router(calls.clone());
    let reply = send(&router, "GET", "/failing", None).await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
    send(&router, "GET", "/failing", None).await;
    assert_eq!(calls.count(), 2);
}

#[tokio::test]
async fn responses_with_a_ttl_expire() {
    let calls = Calls::default();
    let router = router(calls.clone());

    let first = send(&router, "GET", "/ttl", None).await;
    let second = send(&router, "GET", "/ttl", None).await;
    assert_eq!(calls.count(), 1);
    // a cached response keeps its original expiry
    assert_eq!(
        first.headers["x-tapi-expires-at"],
        second.headers["x-tapi-expires-at"]
    );

    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(send(&router, "GET", "/ttl", None).await.body, "2");
}

#[tokio::test]
async fn mutations_invalidate_cached_responses() {
    let calls = Calls::default();
    let router = router(calls.clone());

    assert_eq!(send(&router, "GET", "/tagged", None).await.body, "1");
    let reply = send(&router, "POST", "/tagged", None).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(send(&router, "GET", "/tagged", None).await.body, "2");
}

#[tokio::test]
async fn auth_runs_before_the_cache() {
    let calls = Calls::default();
    let router = router(calls.clone());

    let reply = send(&router, "GET", "/private", Some("alice")).await;
    assert_eq!(reply.body, "1");
    // cached now, but a request Auth rejects never sees it
    let rejected = send(&router, "GET", "/private", None).await;
    assert_eq!(rejected.status, StatusCode::UNAUTHORIZED);
    // any accepted request gets the cached response
    let reply = send(&router, "GET", "/private", Some("bob")).await;
    assert_eq!(reply.body, "1");
    assert_eq!(calls.count(), 1);
}

#[tokio::test]
async fn handlers_read_the_auth_value() {
    let router = router(Calls::default());
    let reply = send(&router, "GET", "/me", Some("alice")).await;
    assert_eq!(reply.body, "\"alice\"");
}

#[tokio::test]
async fn responses_of_handlers_reading_auth_are_never_cached() {
    let calls = Calls::default();
    let router = router(calls.clone());
    let alice = send(&router, "GET", "/me/tagged", Some("alice")).await;
    let bob = send(&router, "GET", "/me/tagged", Some("bob")).await;
    assert_eq!(alice.body, "\"alice\"");
    assert_eq!(bob.body, "\"bob\"");
    assert_eq!(calls.count(), 2);
    // the tags still reach the client
    assert_eq!(bob.headers["x-tapi-tags"], "me");
}

#[tokio::test]
async fn auth_is_tracked_per_request() {
    let calls = Calls::default();
    let router = router(calls.clone());
    // doesn't read Auth: cached, for every accepted user
    assert_eq!(
        send(&router, "GET", "/greeting", Some("alice")).await.body,
        "\"hello\""
    );
    assert_eq!(
        send(&router, "GET", "/greeting", Some("bob")).await.body,
        "\"hello\""
    );
    assert_eq!(calls.count(), 1);
    // reads Auth: never cached
    let uri = "/greeting?personal=true";
    assert_eq!(
        send(&router, "GET", uri, Some("alice")).await.body,
        "\"hello alice\""
    );
    assert_eq!(
        send(&router, "GET", uri, Some("bob")).await.body,
        "\"hello bob\""
    );
    assert_eq!(calls.count(), 3);
}

#[tokio::test]
async fn streams_are_ndjson_and_cached_once_they_ended() {
    let calls = Calls::default();
    let router = router(calls.clone());

    let first = send(&router, "GET", "/stream", None).await;
    assert_eq!(first.headers["content-type"], "application/x-ndjson");
    assert_eq!(first.headers["x-tapi-tags"], "counter");
    assert_eq!(first.body, "1\n10\n");

    let second = send(&router, "GET", "/stream", None).await;
    assert_eq!(calls.count(), 1);
    assert_eq!(second.headers["content-type"], "application/x-ndjson");
    assert_eq!(second.headers["x-tapi-tags"], "counter");
    assert_eq!(second.body, first.body);

    send(&router, "POST", "/tagged", None).await;
    assert_eq!(send(&router, "GET", "/stream", None).await.body, "2\n20\n");
}

#[tokio::test]
async fn failed_streams_are_cut_off_and_not_cached() {
    let calls = Calls::default();
    let router = router(calls.clone());
    for _ in 0..2 {
        let res = router
            .clone()
            .oneshot(Request::get("/stream/broken").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert!(
            axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .is_err()
        );
    }
    assert_eq!(calls.count(), 2);
}

#[tokio::test]
async fn responses_past_max_entry_size_are_served_but_not_cached() {
    // `/tagged` answers with one byte, `/stream` with five ("1\n10\n")
    let calls = Calls::default();
    let router = router_with(calls.clone(), InMemoryCache::new().max_entry_size(3));
    assert_eq!(send(&router, "GET", "/tagged", None).await.body, "1");
    assert_eq!(send(&router, "GET", "/tagged", None).await.body, "1");
    assert_eq!(calls.count(), 1);

    // the stream grows past the limit: served in full, not stored
    assert_eq!(send(&router, "GET", "/stream", None).await.body, "2\n20\n");
    assert_eq!(send(&router, "GET", "/stream", None).await.body, "3\n30\n");
    assert_eq!(calls.count(), 3);

    let calls = Calls::default();
    let router = router_with(calls.clone(), InMemoryCache::new().max_entry_size(0));
    assert_eq!(send(&router, "GET", "/tagged", None).await.body, "1");
    assert_eq!(send(&router, "GET", "/tagged", None).await.body, "2");
}

#[test]
fn streams_are_documented_with_an_item_schema() {
    let document = Api::<Calls>::new("Test", "1.0.0")
        .route("/stream", get(streamed))
        .openapi();
    assert_eq!(document["openapi"], "3.2.0");
    assert_eq!(
        document["paths"]["/stream"]["get"]["responses"]["200"]["content"],
        serde_json::json!({
            "application/x-ndjson": {
                "itemSchema": { "format": "uint", "minimum": 0, "type": "integer" }
            }
        })
    );
}
