use std::{sync::Arc, time::Duration};

use axum::{
    body::{Body, HttpBody as _},
    extract::FromRequestParts,
    extract::{OriginalUri, Request},
    handler::Handler,
    http::{StatusCode, header, request::Parts},
    response::{IntoResponse, Response},
};

use bytes::BytesMut;
use futures::StreamExt;
use toapi_core::{Cache, CacheEntry, Lookup, NDJSON_CONTENT_TYPE};

use crate::{
    auth::AuthSlot,
    response::{TagInfo, TagKind, now_ms},
};

/// What a route needs from the `Api`, put into the request extensions by the
/// tag middleware (routes are built before the `Api` they're added to).
#[derive(Clone)]
pub(crate) struct ServerContext {
    pub cache: Arc<dyn Cache>,
    pub default_ttl: Duration,
}

/// Serves one route method, like the TypeScript request handler:
///
/// 1. the `A` of the handler's `Auth<A>`; when it rejects the request, its
///    rejection is returned and nothing else runs
/// 2. for queries, the cache: a stored response is returned as is
/// 3. the handler, which gets the `A` from step 1
/// 4. for queries whose handler didn't read its `Auth<A>`, a successful
///    response that set tags or a TTL is stored
pub(crate) async fn serve<Au, H, T, S>(handler: H, state: S, req: Request, query: bool) -> Response
where
    Au: FromRequestParts<S> + Send + 'static,
    H: Handler<T, S>,
    S: Clone + Send + Sync + 'static,
{
    let (mut parts, body) = req.into_parts();
    let Some(context) = parts.extensions.get::<ServerContext>().cloned() else {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            "toapi route used outside of a toapi router",
        )
            .into_response();
    };

    let auth = match Au::from_request_parts(&mut parts, &state).await {
        Ok(auth) => auth,
        Err(rejection) => return rejection.into_response(),
    };
    let slot = AuthSlot::new(auth);
    parts.extensions.insert(slot.clone());

    let lookup = if query {
        let key = cache_key(&parts);
        match context.cache.get(&key).await {
            Lookup::Hit(entry) => return cached_response(entry),
            Lookup::Miss(token) => Some((key, token)),
        }
    } else {
        None
    };

    let res = handler.call(Request::from_parts(parts, body), state).await;
    match lookup {
        // a response that depends on who asks must not be served to anyone
        // else, like `authUsed` in the TypeScript server
        Some((key, token)) if !slot.used() => store(&context, key, token, res).await,
        _ => res,
    }
}

/// The request's URL as the client sent it, including the query string and
/// the prefix of a router the API is nested in.
fn cache_key(parts: &Parts) -> String {
    let uri = parts
        .extensions
        .get::<OriginalUri>()
        .map_or(&parts.uri, |original| &original.0);
    format!("GET {uri}")
}

/// Stores a successful response that explicitly set tags or a TTL.
async fn store(context: &ServerContext, key: String, token: u64, res: Response) -> Response {
    let Some(info) = res
        .extensions()
        .get::<TagInfo>()
        .filter(|info| info.kind == TagKind::Cache)
        .filter(|info| !info.tags.is_empty() || info.expires_at.is_some())
        .cloned()
    else {
        return res;
    };
    if !res.status().is_success() {
        return res;
    }

    let ttl = match info.expires_at {
        Some(expires_at) => Duration::from_millis(expires_at.saturating_sub(now_ms())),
        None => context.default_ttl,
    };
    let content_type = res
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("application/json")
        .to_string();
    let (parts, body) = res.into_parts();
    let max_entry_size = context.cache.max_entry_size().unwrap_or(usize::MAX);

    if content_type == NDJSON_CONTENT_TYPE {
        // a stream goes out as it is produced and is stored once it ended,
        // like the clone of the response the TypeScript server caches
        let cache = context.cache.clone();
        let mut chunks = body.into_data_stream();
        let body = async_stream::stream! {
            // `None` once the stream grew past the limit: it isn't stored
            let mut buffer = Some(BytesMut::new());
            while let Some(chunk) = chunks.next().await {
                match chunk {
                    Ok(chunk) => {
                        if let Some(stored) = &mut buffer {
                            if stored.len() + chunk.len() > max_entry_size {
                                buffer = None;
                            } else {
                                stored.extend_from_slice(&chunk);
                            }
                        }
                        yield Ok(chunk);
                    }
                    // a failed stream is cut off and not stored
                    Err(error) => {
                        yield Err(error);
                        return;
                    }
                }
            }
            let Some(buffer) = buffer else { return };
            let entry = CacheEntry {
                body: buffer.freeze(),
                content_type,
                tags: info.tags,
                expires_at: info.expires_at,
            };
            cache.set(key, entry, ttl, token).await;
        };
        return Response::from_parts(parts, Body::from_stream(body));
    }

    // a body known to be past the limit isn't buffered at all
    if body.size_hint().lower() > max_entry_size as u64 {
        return Response::from_parts(parts, body);
    }
    let Ok(body) = axum::body::to_bytes(body, usize::MAX).await else {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            "failed to read the response body",
        )
            .into_response();
    };
    let entry = CacheEntry {
        body: body.clone(),
        content_type,
        tags: info.tags,
        expires_at: info.expires_at,
    };
    if entry.body.len() <= max_entry_size {
        context.cache.set(key, entry, ttl, token).await;
    }
    Response::from_parts(parts, Body::from(body))
}

/// A stored response, tagged like a fresh one so the tag middleware writes
/// its headers.
fn cached_response(entry: CacheEntry) -> Response {
    let mut res = ([(header::CONTENT_TYPE, entry.content_type)], entry.body).into_response();
    res.extensions_mut().insert(TagInfo {
        kind: TagKind::Cache,
        tags: entry.tags,
        expires_at: entry.expires_at,
    });
    res
}
