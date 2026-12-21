import type { ZodType } from "zod/v4";

const streams = new WeakSet<ZodType>();

/**
 * The `response` schema of a handler that returns `TResponse.ndjson(..)`:
 * `item` describes each streamed value.
 *
 * ```ts
 * defineHandler(
 *   { authorize: () => true, response: ndjson(z.object({ value: z.number() })) },
 *   async () => TResponse.ndjson(values()),
 * );
 * ```
 */
export function ndjson<T extends ZodType>(item: T): T {
  const schema = item.clone() as T;
  streams.add(schema);
  return schema;
}

/** Whether `schema` was created by {@link ndjson}. */
export function isNdjson(schema: ZodType | undefined): boolean {
  return schema !== undefined && streams.has(schema);
}
