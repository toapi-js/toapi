import type { Handler, HandlerFn } from "@toapi/common";
import type { Schema } from "@toapi/common";
import type { ZodType } from "zod/v4";

/** A handler that streams `Item`s with `TResponse.ndjson`. */
export function defineHandler<
  Item,
  AuthData,
  Params extends Record<string, unknown> = {},
  Query extends Record<string, unknown> = {},
  Body = undefined,
>(
  schema: Schema<
    AsyncGenerator<Item, void, unknown>,
    AuthData,
    Params,
    Query,
    Body
  > & { stream: ZodType<Item>; response?: never },
  handler: HandlerFn<
    AsyncGenerator<Item, void, unknown>,
    AuthData,
    Params,
    Query,
    Body
  >,
): Handler<AsyncGenerator<Item, void, unknown>, Params, Query, Body>;
export function defineHandler<
  Response,
  AuthData,
  Params extends Record<string, unknown> = {},
  Query extends Record<string, unknown> = {},
  Body = undefined,
>(
  schema: Schema<Response, AuthData, Params, Query, Body>,
  handler: HandlerFn<Response, AuthData, Params, Query, Body>,
): Handler<Response, Params, Query, Body>;
export function defineHandler(
  schema: Schema<any, any, any, any, any>,
  handler: HandlerFn<any, any, any, any, any>,
): Handler<any, any, any, any> {
  return {
    schema,
    handler,
  };
}
