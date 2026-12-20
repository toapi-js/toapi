---
title: "Route types (GetRoute)"
description: "GetRoute describes the callable shape of a client GET, useful for typing wrappers and props."
---

`@toapi/client` exports a helper type that describes the callable signature of a `GET`. You rarely need it when calling the client directly — `createClient` already infers everything — but it is handy for generic wrappers, or for passing a route as a prop.

## `GetRoute`

```ts
export type GetRoute<R, Q = undefined> = Q extends undefined
  ? (query?: {}, req?: RequestInit) => Promise<R> & Observable<R>
  : (query: Q, req?: RequestInit) => Promise<R> & Observable<R>;
```

Describes a `GET` callable that resolves to `R` and is subscribable ([`Observable<R>`](/toapi/client/reference/observable/)).

- **`R`** — the response type.
- **`Q`** *(optional)* — the query-parameter type. When omitted (`undefined`), the query argument is optional; when provided, it becomes required.

```ts
import type { GetRoute } from "@toapi/client";

// A route returning User[] with no required query
type ListUsers = GetRoute<User[]>;

// A route returning User[] with a required { active: boolean } query
type SearchUsers = GetRoute<User[], { active: boolean }>;
```

## Related

- [createClient](/toapi/client/reference/create-client/)
- [Observable](/toapi/client/reference/observable/)
