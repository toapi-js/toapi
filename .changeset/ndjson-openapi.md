---
"@toapi/client": minor
"@toapi/server": minor
"@toapi/common": minor
---

Streamed (`TResponse.ndjson`) responses are described in the OpenAPI document, so the TypeScript and Rust clients built from it get typed streams.

- `@toapi/server`: a handler's `stream` schema describes the items it streams with `TResponse.ndjson`. The OpenAPI document, now version 3.2.0, describes the response as `application/x-ndjson` with that schema as its `itemSchema`.
- `@toapi/client`: `toapi-client types` types such responses as `AsyncGenerator<Item>`.
