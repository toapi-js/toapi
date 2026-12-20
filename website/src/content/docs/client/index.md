---
title: "@toapi/client"
description: "The typed fetch client for Toapi: a proxy that mirrors your API, with deduplication, tag-based revalidation, and subscriptions."
---

`@toapi/client` provides a fully-typed `fetch` client for a Toapi server. You give it the type of your API definition, and it returns a client object whose shape mirrors your routes exactly — every path segment is a property, and every HTTP method is a callable. Request URLs, query parameters, request bodies, and response types are all inferred from your server's `defineApi` type, so a typo or a wrong body shape is a compile error, not a runtime surprise.

Under the hood the client is a `Proxy`. There is no generated code and no build step: property access builds the URL, and calling a method (`.get`, `.post`, `.put`, `.patch`, `.delete`) performs the request.

## Installation

```bash
npm install @toapi/client
```

## Quick start

```ts
import { createClient } from "@toapi/client";
import openapi from "./openapi.json"; // written by @toapi/vite-plugin

const api = createClient(openapi, "https://example.com/api");

// GET /users
const users = await api.users.get();

// GET /users?limit=10
const some = await api.users.get({ limit: 10 });

// POST /users
await api.users.post({ name: "Alice", role: "member" });

// GET /users/123
const user = await api.users.id(123).get();

// DELETE /users/123
await api.users.id(123).delete();
```

Path parameters are functions named after the parameter, like in the Rust client. The client works with TypeScript and Rust Toapi servers alike. See [createClient](/toapi/client/reference/create-client/) for where the document and its types come from.

:::caution[Deprecated]
`createFetchClient<typeof api.routes>(url)`, which takes its types from the server's TypeScript types and path parameters as `client.users["123"]`, is deprecated since Toapi 2.0. The rest of this page describes behavior both clients share; its route table shows the deprecated syntax. See [createFetchClient](/toapi/client/reference/create-fetch-client/).
:::

## How routes map to methods

The property path you access on the client becomes the request path, and the final method call decides the HTTP verb.

| Server route | Client call | Request |
| --- | --- | --- |
| `GET /users` | `client.users.get()` | `GET /users` |
| `GET /users` (with query) | `client.users.get({ active: true })` | `GET /users?active=true` |
| `POST /users` | `client.users.post(body)` | `POST /users` |
| `GET /users/:id` | `client.users[id].get()` | `GET /users/{id}` |
| `PUT /users/:id` | `client.users[id].put(body)` | `PUT /users/{id}` |
| `DELETE /users/:id` | `client.users[id].delete()` | `DELETE /users/{id}` |

Dynamic segments (`:id`) and wildcard segments (`*rest`) accept a `string | number` in the client type, so `client.users[123]` and `client.users["123"]` are both valid.

### Method signatures

- **`.get(query?, req?)`** — performs a `GET`. The first argument is the query object (required only if the route declares required query params); the second is a standard `RequestInit`. Returns a promise that is also an [`Observable`](/toapi/client/reference/observable/).
- **`.post(body?, req?)` / `.put(body?, req?)` / `.patch(body?, req?)`** — performs a mutation with a JSON or `FormData` body. Query params go on `req.query`. Returns a promise augmented with `.revalidated` (see [Revalidation & subscriptions](/toapi/client/reference/revalidation/)).
- **`.delete(query?, req?)`** — performs a `DELETE`. The first argument is the query object; the body is always empty.
- **`.revalidate(query?)`** — forces a re-fetch of the matching `GET` cache entry. See below.

:::note
Bodies are JSON-encoded automatically and a `Content-Type: application/json` header is set for you, unless the body is a `FormData` instance (in which case the browser sets the multipart boundary) or you provide your own `Content-Type`.
:::

## Caching & deduplication

Every `GET` goes through an in-memory cache keyed by URL. If you call `client.users.get()` several times while a request is in flight, only one network request is made and all callers share the same promise. Once a response resolves, subsequent reads are served from the cache until the entry expires or is revalidated.

Cached entries stay until something invalidates them: a tag-matching mutation, an explicit `.revalidate()` call, a scheduled TTL-based revalidation (driven by the `X-TAPI-Expires-At` header and the `maxOverdueTTL` option), or a failed request, which is evicted after a `minTTL`-long delay so the next call retries. `minTTL` also debounces repeated invalidations of the same URL into a single revalidation.

## Tag-based revalidation

Toapi servers attach cache **tags** to `GET` responses via the `X-TAPI-Tags` header. The client remembers which URLs carry which tags. When a mutation (`POST`/`PUT`/`PATCH`/`DELETE`) responds with tags that overlap cached `GET` requests, those cache entries are invalidated: active subscribers are notified and re-fetch immediately, while unsubscribed entries are simply re-fetched on their next `.get()` call.

The client can also receive invalidations pushed from the server out-of-band, over a long-lived connection to the `/__tapi/invalidations` endpoint (or via a service worker `postMessage`). This keeps open views up to date when data changes on the server without the client having triggered the mutation itself. This is enabled by default and can be disabled with the `invalidationsUrl: false` option.

See [Revalidation & subscriptions](/toapi/client/reference/revalidation/) for details.

## Subscriptions

The promise returned by `.get()` also implements [`Observable`](/toapi/client/reference/observable/): call `.subscribe(callback)` to be notified whenever the cache entry for that URL changes. This is the primitive that [`@toapi/react`](/toapi/react/) builds its hooks on, but you can use it directly with any state-management approach.

```ts
const result = client.users.get();
const unsubscribe = result.subscribe((next) => {
  next.then((users) => console.log("users changed:", users));
});
```

## Error handling

Non-`2xx` responses reject with an [`HttpError`](/toapi/client/reference/http-error/) carrying the status code and any structured error payload. Validation failures reported by the server (`application/json+zodissues`) reject with a `ZodError`.

## Public exports

| Export | Kind | Reference |
| --- | --- | --- |
| `createFetchClient` | function | [createFetchClient](/toapi/client/reference/create-fetch-client/) |
| `Client` | type | [createFetchClient](/toapi/client/reference/create-fetch-client/) |
| `Observable` | type | [Observable](/toapi/client/reference/observable/) |
| `GetRoute`, `PostRoute` | types | [Route types](/toapi/client/reference/route-types/) |
| `HttpError` | class (re-export) | [HttpError](/toapi/client/reference/http-error/) |
| `INVALIDATIONS_ROUTE` | constant (re-export) | [Revalidation & subscriptions](/toapi/client/reference/revalidation/) |
| `Logger` | type (re-export) | [createFetchClient](/toapi/client/reference/create-fetch-client/) |
