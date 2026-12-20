---
"@toapi/client": major
"@toapi/server": major
"@toapi/common": major
"@toapi/vite-plugin": minor
---

Toapi 2.0: build the client from the API's OpenAPI document, like the Rust client, so TypeScript and Rust clients and servers work with each other.

- `createFetchClient` and its `client.users["123"]` syntax are deprecated in favor of `createClient(openapi, url)` with `client.users.id(123)`.

- `@toapi/client`: `createClient(openapi, url)` builds the client from an OpenAPI document. Path parameters are functions (`api.users.id(1).get()`). Its types come from `openapi.d.json.ts`, which `toapi-client types openapi.json` (or `writeTypes` from `@toapi/client/codegen`) generates. A new `signal` option stops the invalidation stream, and the client listens to it outside the browser when `invalidationsUrl` is set.
- `@toapi/vite-plugin`: the dev server writes `openapi.json` and `openapi.d.json.ts` whenever the API reloads (`openapi` option).
- `@toapi/server`: `generateOpenAPISchema` describes path and query parameters by the type they are parsed into, marks request bodies as required and defaults `info` to the `oas` of `defineApi`.
- `@toapi/common`, `@toapi/server`: `params` and `query` schemas can parse into any type, e.g. `z.coerce.number()`.
