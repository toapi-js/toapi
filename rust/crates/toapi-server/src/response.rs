use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::{
    Json,
    body::Body,
    http::{HeaderValue, header},
    response::{IntoResponse, Response},
};
use bytes::{BufMut, Bytes, BytesMut};
use futures::{Stream, StreamExt, TryStreamExt, stream::BoxStream};
use serde::Serialize;
use toapi_core::NDJSON_CONTENT_TYPE;

/// The error type a [`Ndjson`] stream may fail with.
pub type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// What the tag middleware does with the tags of a response.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TagKind {
    /// GET: tell the client which tags the response depends on.
    Cache,
    /// Mutation: tell every client that these tags are stale.
    Invalidate,
}

/// Response extension read by the tag middleware and the response cache.
#[derive(Debug, Clone)]
pub(crate) struct TagInfo {
    pub kind: TagKind,
    pub tags: Vec<String>,
    /// Milliseconds since the Unix epoch, sent as `X-TAPI-Expires-At`.
    pub expires_at: Option<u64>,
}

/// Milliseconds since the Unix epoch.
pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// The response of a GET handler: JSON data plus the cache tags it depends on.
///
/// A response with tags or a TTL is also stored in the server's
/// [`Cache`](crate::Cache), under the request's URL, until its TTL (or the
/// API's default TTL) runs out or one of its tags is invalidated. A response
/// with neither is never stored, and neither is the response of a handler
/// that reads the value of its [`Auth`](crate::Auth), since it may depend on
/// who asks.
///
/// ```ignore
/// Ok(Cached::new(user).tags([format!("user:{id}"), "users".into()]).ttl(Duration::from_secs(60)))
/// ```
#[derive(Debug, Clone)]
pub struct Cached<T> {
    pub value: T,
    pub tags: Vec<String>,
    pub ttl: Option<Duration>,
}

impl<T> Cached<T> {
    pub fn new(value: T) -> Self {
        Cached {
            value,
            tags: Vec::new(),
            ttl: None,
        }
    }

    /// Adds tags; clients refetch the response once any of them is invalidated.
    pub fn tags<I>(mut self, tags: I) -> Self
    where
        I: IntoIterator,
        I::Item: Into<String>,
    {
        self.tags.extend(tags.into_iter().map(Into::into));
        self
    }

    /// How long the response may be served from the server's and the
    /// clients' caches.
    pub fn ttl(mut self, ttl: Duration) -> Self {
        self.ttl = Some(ttl);
        self
    }
}

impl<T> Cached<T> {
    fn tag_info(&self) -> TagInfo {
        TagInfo {
            kind: TagKind::Cache,
            tags: self.tags.clone(),
            expires_at: self.ttl.map(|ttl| now_ms() + ttl.as_millis() as u64),
        }
    }
}

impl<T: Serialize> IntoResponse for Cached<T> {
    fn into_response(self) -> Response {
        let info = self.tag_info();
        tagged(Json(self.value).into_response(), info)
    }
}

/// A streamed GET response. It is stored in the server's cache like any
/// other once the stream ended, while the client already receives it.
impl<T: Serialize + Send + 'static> IntoResponse for Cached<Ndjson<T>> {
    fn into_response(self) -> Response {
        let info = self.tag_info();
        tagged(self.value.into_response(), info)
    }
}

fn tagged(mut res: Response, info: TagInfo) -> Response {
    res.extensions_mut().insert(info);
    res
}

/// The response of a mutation handler: JSON data plus the tags it invalidates.
///
/// ```ignore
/// Ok(Invalidates::new(user).tags(["users"]))
/// ```
#[derive(Debug, Clone)]
pub struct Invalidates<T> {
    pub value: T,
    pub tags: Vec<String>,
}

impl<T> Invalidates<T> {
    pub fn new(value: T) -> Self {
        Invalidates {
            value,
            tags: Vec::new(),
        }
    }

    /// Adds tags to invalidate once the handler succeeded.
    pub fn tags<I>(mut self, tags: I) -> Self
    where
        I: IntoIterator,
        I::Item: Into<String>,
    {
        self.tags.extend(tags.into_iter().map(Into::into));
        self
    }
}

impl<T> Invalidates<T> {
    fn tag_info(&self) -> TagInfo {
        TagInfo {
            kind: TagKind::Invalidate,
            tags: self.tags.clone(),
            expires_at: None,
        }
    }
}

impl<T: Serialize> IntoResponse for Invalidates<T> {
    fn into_response(self) -> Response {
        let info = self.tag_info();
        tagged(Json(self.value).into_response(), info)
    }
}

/// A streamed mutation response. The tags are invalidated once the handler
/// returned, before the stream starts.
impl<T: Serialize + Send + 'static> IntoResponse for Invalidates<Ndjson<T>> {
    fn into_response(self) -> Response {
        let info = self.tag_info();
        tagged(self.value.into_response(), info)
    }
}

/// A streamed response body: one JSON value per line
/// (`application/x-ndjson`), the same wire format as `TResponse.ndjson` in
/// the TypeScript server. Return it wrapped in [`Cached`] or [`Invalidates`]:
///
/// ```ignore
/// async fn list_users(_: Auth<Public>, State(db): State<Db>) -> Cached<Ndjson<User>> {
///     Cached::new(Ndjson::new(db.users())).tags(["users"])
/// }
/// ```
///
/// The OpenAPI document describes it as `application/x-ndjson` with
/// `T` as its `itemSchema`, and generated clients turn it into a stream of
/// `T`.
///
/// When a [`Ndjson::try_new`] stream yields an error, or an item fails to
/// serialize, the response is cut off there: the client sees the connection
/// fail instead of the stream ending, and the response isn't cached.
pub struct Ndjson<T> {
    stream: BoxStream<'static, Result<T, BoxError>>,
}

impl<T: Send + 'static> Ndjson<T> {
    /// Streams the items of `stream`.
    pub fn new<S>(stream: S) -> Self
    where
        S: Stream<Item = T> + Send + 'static,
    {
        Ndjson {
            stream: stream.map(Ok).boxed(),
        }
    }

    /// Streams the items of `stream` until it yields an error, which cuts the
    /// response off.
    pub fn try_new<S, E>(stream: S) -> Self
    where
        S: Stream<Item = Result<T, E>> + Send + 'static,
        E: Into<BoxError> + Send + 'static,
    {
        Ndjson {
            stream: stream.map_err(Into::into).boxed(),
        }
    }
}

impl<T> std::fmt::Debug for Ndjson<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ndjson").finish_non_exhaustive()
    }
}

/// One line of an NDJSON body.
fn ndjson_line<T: Serialize>(item: &T) -> Result<Bytes, BoxError> {
    let mut line = BytesMut::new().writer();
    serde_json::to_writer(&mut line, item)?;
    let mut line = line.into_inner();
    line.put_u8(b'\n');
    Ok(line.freeze())
}

impl<T: Serialize + Send + 'static> IntoResponse for Ndjson<T> {
    fn into_response(self) -> Response {
        let body = self
            .stream
            .map(|item| item.and_then(|item| ndjson_line(&item)));
        let mut res = Body::from_stream(body).into_response();
        res.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static(NDJSON_CONTENT_TYPE),
        );
        res
    }
}
