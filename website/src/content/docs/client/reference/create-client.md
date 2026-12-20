---
title: "createClient"
description: "Build a typed client from an OpenAPI document, for a Toapi server written in TypeScript or Rust."
---

`createClient` builds the client for an API from its OpenAPI document. The document is a plain JSON file, so the server can be a TypeScript Toapi server or a Rust one (`rust/` in the repository): both write the same kind of document and speak the same wire protocol.

## Usage

```ts
import { createClient } from "@toapi/client";
import openapi from "./openapi.json";

const api = createClient(openapi, "https://example.com/api");

const user = await api.users.id(123).get();        // GET /users/123
const users = await api.users.get({ limit: 10 });  // GET /users?limit=10
await api.users.post({ name: "Ada", role: "admin" });
await api.users.id(123).put({ name: "Ada", role: "member" });
await api.users.id(123).delete();
```

Static path segments are properties and path parameters are functions named after the parameter, like in the Rust client: `GET /users/{id}` is `api.users.id(123).get()`. Parameter values are URL-encoded.

## Where the document and its types come from

The client is built at runtime from the document's `paths`. Its types come from a declaration file next to the document, `openapi.d.json.ts`, which TypeScript uses for `import openapi from "./openapi.json"`. It needs these compiler options:

```jsonc
{
  "compilerOptions": {
    "resolveJsonModule": true,
    "allowArbitraryExtensions": true
  }
}
```

- **TypeScript server with Vite:** [`@toapi/vite-plugin`](/toapi/vite-plugin/) writes `openapi.json` and `openapi.d.json.ts` whenever the dev server reloads the API. Commit both.
- **Any other document**, e.g. one from a Rust server, or one served at `/__tapi/openapi.json`: generate the types with the CLI that comes with `@toapi/client`:

  ```bash
  npx toapi-client types openapi.json
  ```

  `generateTypes(document)` and `writeTypes(path)` from `@toapi/client/codegen` do the same from code.

### Without Vite

Generate both files with a small script whenever the API changes, e.g. as a `predev`/`prebuild` step:

```ts
// scripts/openapi.ts — run with `node scripts/openapi.ts`
import { writeFile } from "node:fs/promises";
import { generateTypes } from "@toapi/client/codegen";
import { generateOpenAPISchema } from "@toapi/server";
import { api } from "../src/api";

const document = await generateOpenAPISchema(api);
await writeFile("openapi.json", JSON.stringify(document, null, 2) + "\n");
await writeFile("openapi.d.json.ts", generateTypes(document));
```

Without the declaration file, `createClient` returns an untyped client.

The declaration file also exports a type per `components/schemas` entry, so `import type { User } from "./openapi.json"` works. Give a zod schema an `id` (`.meta({ id: "User" })`) to name it; see [generateOpenAPISchema](/toapi/server/reference/generate-openapi-schema/). Responses are only typed when the handler declares a `response` schema.

## Signature

```ts
function createClient<Routes>(
  document: OpenAPIDocument<Routes>,
  apiUrl: string,
  options?: ClientOptions,
): OpenAPIClient<Routes>;
```

## Parameters

### `document`

The OpenAPI document, usually `import openapi from "./openapi.json"`.

### `apiUrl`

**Type**: `string`

The base URL of the API (e.g., `https://example.com/api`). Every request path is appended to this value.

### `options`

**Type**: `ClientOptions` (optional)

| Property           | Type                                                    | Default                            | Description                                                                                                                                       |
| ------------------ | ------------------------------------------------------- | ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| `fetch`            | `(url: string, init: RequestInit) => Promise<Response>` | global `fetch`                     | Custom fetch implementation. Useful for mocking, server-side rendering, or adding global middleware/interceptors.                                 |
| `minTTL`           | `number`                                                | `100`                              | Milliseconds within which repeated invalidations of the same URL are debounced into a single revalidation. Also the delay before a failed entry is evicted from the cache. |
| `maxOverdueTTL`    | `number`                                                | `1000`                             | Upper bound (ms) of the random jitter added when scheduling background revalidations, to avoid stampedes.                                         |
| `logger`           | [`Logger`](#logger)                                     | `console`                          | Object with an optional `error(err)` method used to report fetch/revalidation errors.                                                             |
| `invalidationsUrl` | `string \| false`                                       | `apiUrl + "/__tapi/invalidations"` | URL of the invalidation stream. Pass `false` to disable server-push revalidation. Outside the browser, the client only listens when this is set explicitly. |
| `signal`           | `AbortSignal`                                           | —                                  | Stops listening to the invalidation stream when aborted.                                                                                          |

## Client methods

Every node of the tree has the methods its path has in the document.

### `.get(query?, req?)`

Performs a `GET` request.

- **`query`** _(optional)_ — an object of query parameters. Required only if the operation has required query parameters. `undefined` and `null` values are left out.
- **`req`** _(optional)_ — a standard `RequestInit`.
- **Returns** — a `Promise` resolving to the typed response data, augmented with a [`.subscribe()`](/toapi/client/reference/observable/) method for cache updates.

```ts
const users = await api.users.get({ limit: 10 });
```

### `.post(body?, req?)` &nbsp;·&nbsp; `.put(body?, req?)` &nbsp;·&nbsp; `.patch(body?, req?)`

Performs a mutation request.

- **`body`** — the request body (a JSON-serializable value or a `FormData` instance).
- **`req`** _(optional)_ — a `RequestInit` that may also carry `query` params via `req.query`.
- **Returns** — a `Promise` resolving to the response data, augmented with a `.revalidated` promise that settles once tag-based revalidation triggered by the response has completed.

```ts
await api.users.post({ name: "Alice", role: "member" });

// with query params
await api.users.post({ name: "Alice", role: "member" }, { query: { notify: true } });
```

### `.delete(query?, req?)`

Performs a `DELETE` request (no body). Returns a `Promise` augmented with `.revalidated`, like the other mutations.

### `.revalidate(query?)`

Forces a re-fetch of the cached `GET` entry for the same URL and resolves once it completes. See [Revalidation & subscriptions](/toapi/client/reference/revalidation/).

## Errors

`createClient` throws when the document can't be mapped to a tree, like the Rust generator:

- two paths use different parameter names at the same position (`/users/{id}` and `/users/{name}/posts`)
- a segment or parameter is named like a method of the same node (`get`, `post`, `put`, `patch`, `delete`, or `revalidate` next to a `get`)

## `Logger`

`Logger` is re-exported from `@toapi/common`:

```ts
interface Logger {
  error?: (error: unknown) => void | Promise<void>;
  warn?: (message: string) => void | Promise<void>;
  info?: (message: string) => void | Promise<void>;
}
```

## Related

- [Observable](/toapi/client/reference/observable/)
- [Route types](/toapi/client/reference/route-types/)
- [HttpError](/toapi/client/reference/http-error/)
- [Revalidation & subscriptions](/toapi/client/reference/revalidation/)
