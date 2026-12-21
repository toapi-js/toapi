//! Define a REST API once, on top of axum.
//!
//! ```ignore
//! let api = Api::new("Users", "1.0.0")
//!     .cache(Arc::new(toapi_cache::InMemoryCache::new()))
//!     .route("/users", get(list_users).post(create_user))
//!     .route("/users/{id}", get(get_user).put(update_user));
//!
//! let openapi = api.openapi();                  // serde_json::Value, OpenAPI 3.2
//! let router = api.into_router().with_state(state);
//! ```
//!
//! - Every handler takes [`Auth<A>`] as its first argument, like the
//!   `authorize` of a TypeScript handler (`Auth<Public>` for open routes).
//!   `A` is an extractor that runs before the cache; reading its value marks
//!   the response as depending on who asks, so it isn't cached.
//! - GET handlers return [`Cached<T>`]: the response is tagged so clients can
//!   cache it and know when to refetch it. With tags or a TTL it's also
//!   stored in the server's [`Cache`] under its URL, after `Auth<A>` and
//!   before the handler.
//! - POST/PUT/PATCH/DELETE handlers return [`Invalidates<T>`]: the tags are
//!   published to every connected client over the invalidation stream.
//! - Either can carry a [`Ndjson`] stream instead of a JSON value, which is
//!   sent as `application/x-ndjson`, one JSON value per line, like
//!   `TResponse.ndjson` in the TypeScript server.
//! - Every extractor a handler takes implements [`OperationInput`], which is
//!   how the request schema ends up in the OpenAPI document.
//!
//! The wire protocol (headers, invalidation stream, session cookie, tag
//! hashing) matches the TypeScript `@toapi/server`.

mod api;
mod auth;
mod cache;
mod error;
mod handler;
mod invalidation;
mod openapi;
mod response;
mod route;

pub use api::{Api, MethodRoutes, delete, get, patch, post, put};
pub use auth::{Auth, Public};
pub use cache::{PubSub, RequestCache};
pub use error::HttpError;
pub use handler::{DocumentedHandler, HandlerOutput, MutationKind, QueryKind};
pub use openapi::{Generators, OperationDoc, OperationInput};
pub use response::{BoxError, Cached, Invalidates, Ndjson};

pub use schemars;
pub use toapi_core::{Cache, CacheEntry, Invalidation, Lookup};
