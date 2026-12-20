# @toapi/client

The typed fetch client for Toapi: a proxy that mirrors your [@toapi/server](https://www.npmjs.com/package/@toapi/server) API, with deduplication, tag-based revalidation, and subscriptions.

📚 [Docs](https://toapi-js.github.io/toapi/client/)

## Installation

```bash
npm install @toapi/client
```

## Quick start

```ts
import { createClient } from "@toapi/client";
import openapi from "./openapi.json"; // written by @toapi/vite-plugin, or by a Rust Toapi server

const api = createClient(openapi, "https://example.com/api");

const users = await api.users.get();
await api.users.post({ name: "Alice", role: "member" });
const user = await api.users.id(123).get();
```

The types come from `openapi.d.json.ts` next to the document (with
`resolveJsonModule` and `allowArbitraryExtensions`), which
`@toapi/vite-plugin` writes on every reload, or which you generate with

```bash
npx toapi-client types openapi.json
```

## Deprecated: `createFetchClient`

`createFetchClient<typeof api.routes>(url)`, which takes its types from the
server's TypeScript types and path parameters as `client.users["123"]`, still
works but is deprecated and will be removed in a future major version.
