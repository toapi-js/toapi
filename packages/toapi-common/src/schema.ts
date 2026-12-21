import type { ZodType } from "zod/v4";
import type { MaybePromise } from "./maybe-promise.js";
import type { TRequest } from "./t-request.js";

export type Schema<
  Response,
  AuthData,
  Params extends Record<string, unknown>,
  Query extends Record<string, unknown>,
  Body,
> = {
  __r?: Response;
  __q?: Query;
  __b?: Body;
  /**
   * Parses the path parameters, which arrive as strings, e.g.
   * `z.coerce.number().pipe(z.int())`. The OpenAPI document describes them by
   * the type they are parsed into.
   */
  params?: { [key in keyof Params]: ZodType<Params[key], unknown> };
  /** Parses the query parameters, which arrive as strings or string arrays. */
  query?: {
    [key in keyof Query]: ZodType<Query[key], unknown>;
  };
  body?: ZodType<Body>;
  response?: ZodType<Response>;
  /**
   * The items of a streamed response (`TResponse.ndjson`), instead of
   * `response`. The OpenAPI document describes the response as
   * `application/x-ndjson` with this as its `itemSchema`, which the clients
   * turn into a stream of items.
   */
  stream?: ZodType<
    Response extends AsyncGenerator<infer Item, any, any> ? Item : never
  >;
  authorize: (
    req: TRequest<never, Params, Query, never>,
  ) => MaybePromise<AuthData>;
};
