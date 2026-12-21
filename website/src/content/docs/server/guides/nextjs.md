---
title: "Next.js Setup"
description: "Integrate @toapi/server with the Next.js App Router — a catch-all route handler, typed client, and server components."
---

This guide explains how to integrate Toapi with the Next.js App Router.

## Installation

```bash
npm install @toapi/server @toapi/client zod
# or
pnpm add @toapi/server @toapi/client zod
```

## 1. Define your API

Create a central file to define your API structure. This acts as the source of truth for your routes.

```ts
// src/api.ts
import { defineApi } from "@toapi/server";

export const api = defineApi();
// We'll add routes here later
// .route("/hello", import("./routes/hello"))
```

## 2. Create the route handler

The Next.js App Router uses a catch-all route to handle dynamic API requests. Create a file at `src/app/api/[...tapi]/route.ts`.

This handler captures all requests to `/api/*` and routes them through Toapi.

```ts
// src/app/api/[...tapi]/route.ts
import { createRequestHandler } from "@toapi/server";
import { api } from "@/api"; // Adjust import path as needed

const handler = createRequestHandler(api, {
  basePath: "/api",
});

export const GET = handler;
export const POST = handler;
export const PUT = handler;
export const PATCH = handler;
export const DELETE = handler;
```

## 3. Create the client

To consume your API from client components, create a type-safe fetch client.

Without Vite, generate `openapi.json` and its types with a small script whenever the API changes (see [createClient](/toapi/client/reference/create-client/#without-vite)):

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

```ts
// src/client.ts
"use client";

import { createClient } from "@toapi/client";
import openapi from "../openapi.json";

export const client = createClient(openapi, "/api");
```

## 4. Add a route

Create a route handler file. For example, `src/routes/hello.ts`:

```ts
// src/routes/hello.ts
import { defineHandler, TResponse } from "@toapi/server";
import { z } from "zod";

export const GET = defineHandler(
  { authorize: () => true, response: z.object({ message: z.string() }) },
  async () => {
    return TResponse.json({ message: "Hello from Toapi!" });
  },
);
```

And register it in `src/api.ts`:

```ts
// src/api.ts
import { defineApi } from "@toapi/server";

export const api = defineApi().route("/hello", import("./routes/hello"));
```

## 5. Usage in components

### Client components

Use the client in your interactive components:

```tsx
// src/app/page.tsx
"use client";

import { useState, useEffect } from "react";
import { client } from "@/client";

export default function ClientPage() {
  const [msg, setMsg] = useState("");

  useEffect(() => {
    client.hello.get().then((data) => setMsg(data.message));
  }, []);

  if (!msg) return <div>Loading...</div>;

  return <h1>{msg}</h1>;
}
```

:::tip
For a first-class React integration with hooks and Suspense, see [`@toapi/react`](/toapi/react/).
:::

### Server components

For Server Components, skip the HTTP overhead by pairing [`createRequestHandler`](/toapi/server/reference/create-request-handler/) with `createClient`. This calls your handlers directly.

Create a server-only client instance:

```ts
// src/server-client.ts
import { createClient } from "@toapi/client";
import { createRequestHandler } from "@toapi/server";
import openapi from "../openapi.json";
import { api } from "@/api";

const handler = createRequestHandler(api);
export const serverClient = createClient(openapi, "http://localhost", {
  fetch: (url, init) => handler(new Request(url, init)),
  invalidationsUrl: false,
});
```

Then use it in your Server Component:

```tsx
// src/app/page.tsx
import { serverClient } from "@/server-client";

export default async function ServerPage() {
  const data = await serverClient.hello.get();

  return <h1>{data.message}</h1>;
}
```

## 6. Revalidation stream

To enable tag-based revalidation across all cache layers, expose the invalidation stream. `defineApi` automatically creates a [`PubSub`](/toapi/server/reference/pub-sub/) instance, so no extra setup is needed for single-host deployments.

The catch-all handler already serves the stream at `/api/__tapi/invalidations`. If you prefer a dedicated route, add one at `src/app/api/revalidate/route.ts`:

```ts
// src/app/api/revalidate/route.ts
import { streamRevalidatedTags } from "@toapi/server";
import { api } from "@/api";

export const GET = () => {
  return streamRevalidatedTags({
    cache: api.cache,
  });
};
```

For setting up a service worker that connects to this endpoint, see the [`@toapi/worker`](/toapi/worker/) package. For details on how the cache layers interact, see [Caching Strategies](/toapi/server/reference/caching/).
