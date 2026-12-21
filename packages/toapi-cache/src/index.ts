export type Json =
  | string
  | number
  | boolean
  | null
  | Json[]
  | { [key: string]: Json };

export interface CacheEntry {
  data?: Json | null;
  attachment?: Uint8Array | null;
}

export interface Subscription {
  (tags: string[], meta?: Json): void;
}

export interface Cache {
  /**
   * The largest response body, in bytes, this cache stores. The server
   * doesn't buffer responses past it. No limit when unset.
   */
  readonly maxEntrySize?: number;
  get(key: string): Promise<CacheEntry | null>;
  set(
    input: CacheEntry & { key: string; ttl: number; tags: string[] }
  ): Promise<void>;
  /** @deprecated use invalidate instead
   *
   * invalidate is more idiomatic naming for a cache (and this is clearly a pure cache, not general purpose database).
   * it is also consistent with the wording used in the tapi server package.
   */
  delete(tags: string[], meta?: { clientId?: string }): Promise<void>;
  invalidate(tags: string[], meta?: { clientId?: string }): Promise<void>;
  subscribe(callback: Subscription): () => void;
}

/** The default `maxEntrySize`: 1 MiB, the item size limit memcached uses. */
export const DEFAULT_MAX_ENTRY_SIZE = 1024 * 1024;

export interface CacheOptions {
  /**
   * The largest response body, in bytes, that is cached at all. Larger
   * responses are served as usual but not stored, and the server stops
   * buffering a streamed response once it grows past this.
   * Defaults to {@link DEFAULT_MAX_ENTRY_SIZE} (1 MiB). `Infinity` disables the limit.
   */
  maxEntrySize?: number;
}

