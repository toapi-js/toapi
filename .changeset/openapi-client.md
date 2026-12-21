---
"@toapi/client": major
"@toapi/server": major
"@toapi/common": major
"@toapi/vite-plugin": minor
---

Toapi 2.0: build the client from the API's OpenAPI document, like the Rust client, so TypeScript and Rust clients and servers work with each other.

- **Breaking:** `createFetchClient`, the `Client` type and `PostRoute` are removed, and with them the `client.users["123"]` syntax. Build the client from the API's OpenAPI document with `createClient(openapi, url)` instead, and call path parameters as functions: `client.users.id(123)`. Responses are typed from the handlers' `response` schemas.
- **Breaking:** `defineHandler` requires a `response` schema, since the client's response types come from it. Use `z.void()` for handlers returning `TResponse.void()`, and the new `ndjson(item)` for handlers streaming with `TResponse.ndjson(..)`: the OpenAPI document describes their items as `application/x-ndjson`, and the client types them as `AsyncGenerator<Item>`.

- `@toapi/client`: `createClient(openapi, url)` builds the client from an OpenAPI document. Path parameters are functions (`api.users.id(1).get()`). Its types come from `openapi.d.json.ts`, which `toapi-client types openapi.json` (or `writeTypes` from `@toapi/client/codegen`) generates. A new `signal` option stops the invalidation stream, and the client listens to it outside the browser when `invalidationsUrl` is set.
- `@toapi/vite-plugin`: the dev server writes `openapi.json` and `openapi.d.json.ts` whenever the API reloads (`openapi` option).
- `@toapi/server`: `generateOpenAPISchema` describes path and query parameters by the type they are parsed into (path parameters without a schema as strings), marks request bodies as required, leaves out the content of `z.void()` responses and defaults `info` to the `oas` of `defineApi`.
- `@toapi/common`, `@toapi/server`: `params` and `query` schemas can parse into any type, e.g. `z.coerce.number()`.
