---
"@toapi/cache": minor
"@toapi/server": minor
---

Caches skip responses larger than `maxEntrySize`.

- `@toapi/cache`: every cache takes a `maxEntrySize` option (bytes, default 1 MiB, `Infinity` for no limit). Larger entries aren't stored.
- `@toapi/server`: responses past the cache's `maxEntrySize` aren't buffered for the cache. Streamed responses are served in full but stop being buffered once they grow past it, and are no longer held back until the stream ended before being sent.
