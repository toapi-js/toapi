import type { Schema } from "./schema.js";
import type { TRequest } from "./t-request.js";
import type { TResponse } from "./t-response.js";

export type HandlerFn<Response, AuthData, Params, Query, Body> = (
  request: TRequest<AuthData, Params, Query, Body>
) => Promise<
  TResponse<Response> | TResponse<AsyncGenerator<Response, void, unknown>>
>;

export type Handler<
  Response,
  Params extends Record<string, unknown>,
  Query extends Record<string, unknown>,
  Body
> = {
  schema: Schema<Response, unknown, Params, Query, Body>;
  handler: HandlerFn<Response, any, Params, Query, Body>;
};
