---
title: "createClient"
description: "Build a typed client from an OpenAPI document, for a Toapi server written in TypeScript or Rust."
---

`createClient` builds the client from the API's OpenAPI document instead of the server's TypeScript types. The document is a plain JSON file, so the server can be a TypeScript Toapi server or a Rust one (`rust/` in the repository): both write the same kind of document and speak the same wire protocol.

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

The methods take the same arguments and return the same values as the ones of [`createFetchClient`](/toapi/client/reference/create-fetch-client/): `get` returns a promise that is also an [`Observable`](/toapi/client/reference/observable/), mutations have `.revalidated`, and caching, deduplication and tag-based revalidation work the same way.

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

- **TypeScript server with Vite:** [`@toapi/vite-plugin`](/toapi/vite-plugin/) writes `openapi.json` and `openapi.d.json.ts` whenever the dev server reloads the API.
- **Any other document**, e.g. one from a Rust server: generate the types with the CLI that comes with `@toapi/client`:

  ```bash
  npx toapi-client types openapi.json
  ```

  `generateTypes(document)` and `writeTypes(path)` from `@toapi/client/codegen` do the same from code.

Without the declaration file, `createClient` returns an untyped client.

The declaration file also exports a type per `components/schemas` entry, so `import type { User } from "./openapi.json"` works.

## Signature

```ts
function createClient<Routes>(
  document: OpenAPIDocument<Routes>,
  apiUrl: string,
  options?: {
    fetch?: (url: string, init: RequestInit) => Promise<Response>;
    minTTL?: number;
    maxOverdueTTL?: number;
    logger?: Logger;
    invalidationsUrl?: string | false;
    signal?: AbortSignal;
  },
): OpenAPIClient<Routes>;
```

The options are those of [`createFetchClient`](/toapi/client/reference/create-fetch-client/), plus `signal`, which stops listening to the invalidation stream when aborted. Outside the browser the client only listens to the invalidation stream when `invalidationsUrl` is set explicitly.

## Errors

`createClient` throws when the document can't be mapped to a tree, like the Rust generator:

- two paths use different parameter names at the same position (`/users/{id}` and `/users/{name}/posts`)
- a segment or parameter is named like a method (`get`, `post`, `put`, `patch`, `delete`, `revalidate`)
