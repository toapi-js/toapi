// runs against a local axum server, so native targets only
#![cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]

//! Streamed (NDJSON) responses: parsed line by line however the chunks
//! split them, and a streamed mutation invalidates its tags.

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
    http::header,
    response::IntoResponse,
    routing::{get, post},
};
use bytes::Bytes;
use futures::StreamExt;
use toapi_client::{Client, Error, Query, Request, Streaming};

struct GetItems;

impl Request for GetItems {
    type Kind = Streaming;
    type Response = u32;
    const METHOD: toapi_client::Method = toapi_client::Method::GET;
    const TEMPLATE: &'static str = "/items";

    fn path(&self) -> String {
        "/items".into()
    }
}

struct GetBroken;

impl Request for GetBroken {
    type Kind = Streaming;
    type Response = u32;
    const METHOD: toapi_client::Method = toapi_client::Method::GET;
    const TEMPLATE: &'static str = "/broken";

    fn path(&self) -> String {
        "/broken".into()
    }
}

struct PostItems;

impl Request for PostItems {
    type Kind = Streaming;
    type Response = u32;
    const METHOD: toapi_client::Method = toapi_client::Method::POST;
    const TEMPLATE: &'static str = "/items";

    fn path(&self) -> String {
        "/items".into()
    }
}

struct GetCount;

impl Request for GetCount {
    type Kind = Query;
    type Response = usize;
    const METHOD: toapi_client::Method = toapi_client::Method::GET;
    const TEMPLATE: &'static str = "/count";

    fn path(&self) -> String {
        "/count".into()
    }
}

fn ndjson(chunks: &'static [&'static str]) -> impl IntoResponse {
    let chunks = futures::stream::iter(chunks).then(|chunk| async move {
        // separate chunks on the wire
        tokio::time::sleep(Duration::from_millis(5)).await;
        Ok::<_, std::io::Error>(Bytes::from_static(chunk.as_bytes()))
    });
    (
        [
            (header::CONTENT_TYPE, "application/x-ndjson"),
            (header::HeaderName::from_static("x-tapi-tags"), "count"),
        ],
        Body::from_stream(chunks),
    )
}

async fn start_server() -> String {
    let count = Arc::new(AtomicUsize::new(0));
    let router = Router::new()
        // lines split across chunks, a keepalive line and no final newline
        .route("/items", get(|| async { ndjson(&["1\n2", "2\n\n", "3"]) }))
        .route(
            "/broken",
            get(|| async { ndjson(&["1\n", "{oops\n", "3\n"]) }),
        )
        .route("/items", post(|| async { ndjson(&["7\n"]) }))
        .route(
            "/count",
            get(move || {
                let count = count.clone();
                async move {
                    let n = count.fetch_add(1, Ordering::SeqCst);
                    (
                        [(header::HeaderName::from_static("x-tapi-tags"), "count")],
                        n.to_string(),
                    )
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    format!("http://{addr}")
}

fn client(base_url: &str) -> Client {
    Client::builder(base_url).invalidation_stream(false).build()
}

#[tokio::test]
async fn items_are_parsed_line_by_line() {
    let client = client(&start_server().await);
    let items: Vec<u32> = client
        .call(GetItems)
        .await
        .unwrap()
        .map(Result::unwrap)
        .collect()
        .await;
    assert_eq!(items, [1, 22, 3]);
}

#[tokio::test]
async fn a_line_that_does_not_decode_ends_the_stream() {
    let client = client(&start_server().await);
    let items: Vec<Result<u32, Error>> = client.call(GetBroken).await.unwrap().collect().await;
    assert_eq!(items.len(), 2);
    assert_eq!(*items[0].as_ref().unwrap(), 1);
    assert!(matches!(items[1], Err(Error::Decode(_))));
}

#[tokio::test]
async fn a_streamed_mutation_invalidates_its_tags() {
    let client = client(&start_server().await);
    assert_eq!(*client.call(GetCount).await.unwrap(), 0);
    // cached
    assert_eq!(*client.call(GetCount).await.unwrap(), 0);

    let items: Vec<u32> = client
        .call(PostItems)
        .await
        .unwrap()
        .map(Result::unwrap)
        .collect()
        .await;
    assert_eq!(items, [7]);
    // the POST's `count` tag dropped the cached count
    assert_eq!(*client.call(GetCount).await.unwrap(), 1);
}
