# @toapi/client

The typed fetch client for Toapi: a proxy that mirrors your [@toapi/server](https://www.npmjs.com/package/@toapi/server) API, with deduplication, tag-based revalidation, and subscriptions.

📚 [Docs](https://toapi-js.github.io/toapi/client/)

## Installation

```bash
npm install @toapi/client
```

## Quick start

```ts
import { createFetchClient } from "@toapi/client";
import type { api } from "./api"; // the type of your server's defineApi(...)

const client = createFetchClient<typeof api.routes>("https://example.com/api");

const users = await client.users.get();
await client.users.post({ name: "Alice" });
const user = await client.users["123"].get();
```

## Building the client from OpenAPI

`createClient` builds the client from the API's OpenAPI document instead, so it
works for Rust Toapi servers too. Path parameters are functions, like in the
Rust client:

```ts
import { createClient } from "@toapi/client";
import openapi from "./openapi.json";

const api = createClient(openapi, "https://example.com/api");
const user = await api.users.id(123).get();
await api.users.id(123).put({ name: "Ada", role: "member" });
```

The types come from `openapi.d.json.ts` next to the document (with
`resolveJsonModule` and `allowArbitraryExtensions`), which
`@toapi/vite-plugin` writes on every reload, or which you generate with

```bash
npx toapi-client types openapi.json
```
