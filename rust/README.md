# Toapi for Rust

The Toapi concepts in Rust: define the API once on the server, generate an
OpenAPI document from it, generate a typed client from that document, and keep
client caches fresh with tag-based invalidation and an invalidation stream.

```
users-server (axum handlers + toapi-server)
   │  api().openapi()
   ▼
openapi.json  (committed; a test fails when it is out of date)
   │  toapi_client::generate!(..) (or toapi-codegen in build.rs)
   ▼
users-client  (api.users.id(1).get() path tree + request types + toapi-client runtime)
```

The wire protocol (`X-TAPI-Tags`, `X-TAPI-Expires-At`, `/__tapi/invalidations`,
`/__tapi/openapi.json`, the `__tapi-session` cookie and tag hashing) is the
same as in the TypeScript packages.

## Crates

| Crate | |
|---|---|
| `toapi-core` | Wire constants, the route naming scheme and the server `Cache` trait, shared by everything else |
| `toapi-server` | `Api` builder on axum, `Cached`/`Invalidates` responses, invalidation stream, OpenAPI |
| `toapi-cache` | Server `Cache` implementations: `InMemoryCache` |
| `toapi-codegen` | OpenAPI → path tree, call builders and request types; used by `generate!` and build scripts |
| `toapi-client` | `Client` with tag cache, `watch()` streams and the invalidation stream listener; re-exports `generate!` |
| `toapi-macros` | `generate!`: runs `toapi-codegen` at compile time |

## Server: define the API

The handler signatures are the definition. GET handlers return `Cached<T>`,
mutations return `Invalidates<T>`; anything else doesn't compile. The first
argument of every handler is `Auth<A>`, like the `authorize` of a TypeScript
handler.

```rust
/// The signed in user. As `Auth<Session>` it runs before the cache and the
/// handler; a rejection is the response.
impl<S: Send + Sync> FromRequestParts<S> for Session { .. }

async fn get_user(
    _: Auth<Public>, // every request may call it
    State(state): State<AppState>,
    Path(UserPath { id }): Path<UserPath>,
) -> Result<Cached<User>, HttpError> {
    let user = state.find(id).ok_or_else(HttpError::not_found)?;
    Ok(Cached::new(user).tags([format!("user:{id}")]))
}

async fn update_user(
    session: Auth<Session>, // only signed in users may call it
    State(state): State<AppState>,
    Path(UserPath { id }): Path<UserPath>,
    Json(body): Json<NewUser>,
) -> Result<Invalidates<User>, HttpError> {
    let user = state.update(id, body, &session.name)?;
    Ok(Invalidates::new(user).tags(["users".to_string(), format!("user:{id}")]))
}

pub fn api() -> Api<AppState> {
    Api::new("Users", "1.0.0")
        .cache(Arc::new(InMemoryCache::new()))
        .route("/users", get(list_users).post(create_user))
        .route("/users/{id}", get(get_user).put(update_user))
}

let router = axum::Router::new()
    .nest("/api", api().into_router())
    .with_state(AppState::default());
```

- `A` in `Auth<A>` is an extractor that doesn't read the body
  (`FromRequestParts`). It runs before the cache lookup; when it rejects a
  request, the rejection is the response. `Public` accepts every request.
  A handler without `Auth<A>` first doesn't compile.
- Every extractor implements `OperationInput`, which feeds the OpenAPI
  document. `Path`, `Query`, `Json`, `State`, `Extension`, `HeaderMap`,
  `Method`, `Uri`, `RequestCache` and `Auth` are covered; custom extractors
  (auth) implement it themselves, e.g. to add a `401` response.
- `route` panics when the `{placeholders}` don't match the handler's `Path<T>`.

### Caching and invalidation

Responses and invalidations go through the `Cache`, like in the TypeScript
server:

- A GET request runs its `Auth<A>` extractor, then looks up its URL in the cache, then
  runs the handler on a miss. A successful `Cached<T>` that set tags or a TTL
  is stored until its TTL (or `.default_ttl(..)`, 14 days by default) runs out
  or one of its tags is invalidated. Responses without tags or a TTL are
  never stored.
- Reading the value of `Auth<A>` (through `Deref` or `into_inner()`) is
  tracked at runtime, like `authUsed` in the TypeScript server: a response
  whose handler read it may depend on who asks, so it is never stored. A
  handler that takes `_: Auth<Session>` only for the check stays cacheable.
- Every request `Auth<A>` accepts gets the cached response for a URL. A
  handler that reads the value only on some requests may be cached on one
  where it didn't, so read it unconditionally when the response depends on
  it.
- A successful `Invalidates<T>` deletes the entries carrying its tags before
  the response goes out, then sends the tags to the invalidation streams. A
  response computed while its tags were invalidated isn't stored.
- `PubSub`, the default, caches nothing and only passes invalidations on.
  `toapi_cache::InMemoryCache` caches within one process;
  `.cache(Arc::new(..))` sets it. Other caches (Redis, Postgres) implement
  the `Cache` trait from `toapi-core`.
- Responses larger than the cache's `max_entry_size` (`InMemoryCache`
  defaults to 1 MiB, change it with `.max_entry_size(bytes)`) are served but
  not stored; a stream stops being buffered once it grows past it.
- Tags can be invalidated imperatively: in a handler through the
  `RequestCache` extractor (`cache.invalidate(["users"]).await`, attributed to
  the calling client like `req.invalidate`), elsewhere through the `Cache` you
  passed to `.cache(..)` and kept a clone of.
- `.hash_secret(..)`, `.throttle(..)`, `.keepalive(..)` and
  `.invalidation_filter(..)` configure the invalidation stream.

### Streamed responses

`Ndjson<T>` streams a response as NDJSON (`application/x-ndjson`, one JSON
value per line), the same wire format as `TResponse.ndjson` in the
TypeScript server. It goes inside `Cached` or `Invalidates`:

```rust
async fn stream_users(_: Auth<Public>, State(state): State<AppState>) -> Cached<Ndjson<User>> {
    Cached::new(Ndjson::new(state.users_stream())).tags(["users"])
}
```

- `Ndjson::new` takes a `Stream<Item = T>`, `Ndjson::try_new` a
  `Stream<Item = Result<T, E>>`. An error, or an item that fails to
  serialize, cuts the response off, so the client sees a failed stream
  rather than a short one.
- A tagged streamed GET goes out as it is produced and is stored in the
  cache once it ended; a cut off one isn't stored. Cache hits are replayed
  as NDJSON.
- The OpenAPI document describes it as `application/x-ndjson` with `T` as
  its `itemSchema` (OpenAPI 3.2's sequential media types).

The generated client turns such operations into `Streaming` requests:
awaiting the call resolves to a `ResponseStream<T>` once the response
started. Streams aren't cached or watchable; a streamed mutation invalidates
its tags when its response starts.

```rust
let mut users = api.users.stream.get().await?;
while let Some(user) = users.next().await {
    println!("{}", user?.name);
}
```

## OpenAPI

`api().openapi()` returns the OpenAPI 3.2 document. The example commits it as
`openapi.json` and checks it with a test:

```sh
UPDATE_OPENAPI=1 cargo test -p users-server --test openapi
```

## Client

```rust
// src/lib.rs
toapi_client::generate!("../users-server/openapi.json");
```

`generate!` reads the OpenAPI document at compile time (the path is relative
to the crate's `Cargo.toml`) and expands to the client code. The crate is
rebuilt when the document changes.

Alternatively, generate the code from a build script, which leaves a readable
file in `OUT_DIR` that go-to-definition can jump into:

```rust
// build.rs (with toapi-codegen as a build-dependency)
fn main() {
    toapi_codegen::build("../users-server/openapi.json").unwrap();
}

// src/lib.rs
include!(concat!(env!("OUT_DIR"), "/toapi_client.rs"));
```

The generated code is a path tree rooted at `Api`. Static path segments are
fields, parameters are methods, and HTTP methods return call builders that
take query parameters and body fields through setters:

```rust
use users_client::*;

let api = Api::new("http://localhost:3000/api");

let user  = api.users.id(123).get().await?;                 // GET /users/{id}
let users = api.users.get().limit(10).await?;               // GET /users?limit=10
let user  = api.users.id(123).put().name("Alicia").role(Role::Member).await?;
api.users.id(123).delete().await?;

let mut live = api.users.id(123).get().watch();             // Stream<Item = Result<Arc<User>, Error>>
```

- Parameters are typed: `.id("123")` doesn't compile when `{id}` is a `u64`.
- Optional query parameters and body fields can be left out. Required ones are
  tracked in the builder's type: a call missing one can't be awaited, and the
  error names it (`PostUsersCall<Set, Unset<required::role>>` is not a future).
- `.query(..)` and `.body(..)` take a whole query or body struct instead,
  e.g. `api.users.post().body(new_user)`. A whole body sets all of its
  required fields; individual setters can still follow it.
- Only GET calls have `.watch()`.
- Queries are cached by URL the moment they start, so concurrent queries for
  the same URL share one request. Each response is parsed once; queries and
  `watch()` streams resolve to an `Arc` of the parsed value, shared with the
  cache (`Arc<User>`, `Arc<Vec<User>>`). Mutations aren't cached and resolve
  to plain values.
- Awaiting a mutation deletes the cache entries carrying the tags it
  returned, publishes their URLs to the `watch()` streams and resolves once
  the watched ones were refetched. Mutations by other clients arrive over the
  invalidation stream and are handled the same way.
- Failed requests are dropped from the cache after `min_ttl` (100ms by
  default), responses with a TTL once it's over, plus a random delay of up to
  `max_overdue_ttl` (1s by default). Both are set on the client builder, like
  `minTTL` and `maxOverdueTTL` in the TypeScript client:
  `Client::builder(url).min_ttl(Duration::from_millis(500)).build()`.
- When the invalidation stream reconnects, the whole cache is dropped. A
  stream that sends nothing, not even a keepalive, for
  `invalidation_stream_timeout` (30s by default) is reconnected.

### Generated names

| `GET /users/{id}` | |
|---|---|
| `GetUsersByIdRequest` | The whole request: path parameters, `query` and `body` |
| `GetUsersByIdQuery` | Query parameters |
| `PutUsersByIdRequestBody` | Request body |
| `GetUsersByIdResponseBody` | Response body |
| `GetUsersByIdCall` | Call builder, returned by `api.users.id(..).get()` |
| `UsersByIdRoute` | Tree node, returned by `api.users.id(..)` |

The request structs implement `toapi_client::Request` and can be run directly,
e.g. to pass requests around as values:

```rust
let request = api.users.id(123).get().into_request(); // GetUsersByIdRequest { id: 123 }
let user = api.client().call(request).await?;
let user = api.client().call(GetUsersByIdRequest { id: 123 }).await?;
```

## WebAssembly

`toapi-client` and generated clients work in the browser
(`wasm32-unknown-unknown`):

- Requests go through the browser's `fetch`, tasks run with
  `wasm_bindgen_futures::spawn_local`, timers use `gloo-timers`, and the clock
  is `Date.now()`.
- Futures and streams from the client are `Send` on native targets only
  (`toapi_client::__private::MaybeSend`); the browser runs everything on one
  thread.
- The browser keeps cookies, and the client sends them with every request, so
  the server can tell a client's own invalidations apart. A cross-origin API
  has to allow credentials in its CORS headers.

The tests in `crates/toapi-client/tests/wasm.rs` run the client in Node
against a small HTTP server written in JavaScript:

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version <wasm-bindgen version in Cargo.lock>
cargo test -p toapi-client --target wasm32-unknown-unknown --test wasm
```

## TypeScript

Rust and TypeScript clients and servers work with each other: the TypeScript
server (`@toapi/server`) writes the same kind of OpenAPI document, and the
TypeScript client can be built from a document with `createClient`, with the
same path tree (`api.users.id(1).get()`):

```ts
import { createClient } from "@toapi/client";
import openapi from "./openapi.json";

const api = createClient(openapi, "http://localhost:3000/api");
const user = await api.users.id(1).get();
```

`npx toapi-client types openapi.json` writes the types for it
(`openapi.d.json.ts`, committed next to `examples/users-server/openapi.json`).

[`examples/users`](../examples/users) is the example API in TypeScript. The
end-to-end tests run the Rust client against both servers
(`examples/users-client/tests/e2e.rs`; the TypeScript server's are ignored by
default, run them with `--include-ignored` after `pnpm install && pnpm build`)
and the TypeScript client against both servers (`examples/users/tests`).

## Not covered yet

- Redis/Postgres caches (implement `Cache`), for caching across server
  processes.
- Multipart bodies, array query parameters.
