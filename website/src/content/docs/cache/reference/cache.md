---
title: "Cache"
description: "The Cache interface — the common contract shared by every @toapi/cache backend."
---

The `Cache` interface is the common contract shared by all cache implementations. You can swap between [InMemoryCache](/toapi/cache/reference/in-memory-cache/), [FilesystemCache](/toapi/cache/reference/filesystem-cache/), [RedisCache](/toapi/cache/reference/redis-cache/), and [PostgresCache](/toapi/cache/reference/postgres-cache/) without changing any calling code.

```ts
import type { Cache } from "@toapi/cache";
```

## Interface

```ts
interface Cache {
  readonly maxEntrySize?: number;
  get(key: string): Promise<CacheEntry | null>;
  set(input: CacheEntry & { key: string; ttl: number; tags: string[] }): Promise<void>;
  delete(tags: string[], meta?: { clientId?: string }): Promise<void>;
  subscribe(callback: Subscription): () => void;
}
```

## Properties

### `maxEntrySize`

The largest response body (`attachment`), in bytes, that the cache stores. `set` silently skips larger entries, and the server doesn't buffer a response past it: a response whose `Content-Length` is larger isn't read for the cache at all, and a streamed (`TResponse.ndjson`) response is served in full but stops being buffered, and isn't stored, once it grows past the limit. No limit when unset.

All caches in `@toapi/cache` take it as the `maxEntrySize` constructor option (`CacheOptions`), defaulting to `DEFAULT_MAX_ENTRY_SIZE`, 1 MiB (the item size limit memcached uses). Pass `Infinity` to cache responses of any size.

## Methods

### `get(key)`

Retrieves a cache entry by its key. Returns `null` if the key does not exist or has expired.

- **Parameters**:
  - `key`: `string` — The cache key.
- **Returns**: `Promise<CacheEntry | null>`

### `set(input)`

Stores a cache entry.

- **Parameters**:
  - `input.key`: `string` — The cache key.
  - `input.data`: `Json | null` — JSON-serializable data to store.
  - `input.attachment`: `Uint8Array | null` — Optional binary data to store alongside the JSON data.
  - `input.ttl`: `number` — Time-to-live in seconds.
  - `input.tags`: `string[]` — Tags for later invalidation.
- **Returns**: `Promise<void>`

### `delete(tags, meta?)`

Deletes all cache entries that have any of the given tags and notifies subscribers.

- **Parameters**:
  - `tags`: `string[]` — Tags to invalidate.
  - `meta`: `Json` — Optional metadata forwarded to subscribers.
- **Returns**: `Promise<void>`

### `subscribe(callback)`

Registers a callback that is invoked whenever `delete` is called. Returns an unsubscribe function.

- **Parameters**:
  - `callback`: `(tags: string[], meta?: Json) => void`
- **Returns**: `() => void` — Call this to unsubscribe.

## Related Types

### `CacheEntry`

```ts
interface CacheEntry {
  data?: Json | null;
  attachment?: Uint8Array | null;
}
```

Each entry can hold JSON `data`, a binary `attachment`, or both.

### `Json`

```ts
type Json = string | number | boolean | null | Json[] | { [key: string]: Json };
```

The type of any JSON-serializable value accepted as `data`.

### `Subscription`

```ts
interface Subscription {
  (tags: string[], meta?: Json): void;
}
```

The callback signature passed to [`subscribe`](#subscribecallback). It receives the invalidated `tags` and any `meta` forwarded by `delete`.
