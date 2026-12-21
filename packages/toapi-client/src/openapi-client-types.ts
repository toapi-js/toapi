import type { Observable } from "@toapi/common";

/** Mutations resolve once the queries they invalidated were refetched. */
export type Revalidating<T> = {
  revalidated: Promise<T>;
};

/** One operation of a route, as `toapi-client types` generates it. */
export interface Operation {
  params: Record<string, unknown>;
  query: Record<string, unknown>;
  body?: unknown;
  response: unknown;
}

export type HttpMethod = "get" | "post" | "put" | "patch" | "delete";

/** The operations of every path, keyed by OpenAPI path (`/users/{id}`). */
export type RouteMap = Record<string, Partial<Record<HttpMethod, Operation>>>;

/**
 * An OpenAPI document. `Routes` only exists in the types: it is declared by
 * the `openapi.d.json.ts` file generated next to `openapi.json`, which
 * doesn't import anything so it works wherever the document lives.
 */
export interface OpenAPIDocument<Routes = unknown> {
  openapi: string;
  info?: { title: string; version: string };
  paths?: Record<string, unknown>;
  components?: Record<string, unknown>;
  readonly "~routes"?: Routes;
}

/**
 * The client tree for `Routes`: static path segments are properties,
 * parameters are functions and HTTP methods make the requests.
 *
 * `GET /users/{id}` is `client.users.id(1).get()`.
 */
export type OpenAPIClient<Routes> = unknown extends Routes
  ? // a document without generated types
    any
  : Routes extends RouteMap
    ? ClientNode<Routes, "">
    : never;

type Key<R> = keyof R & string;

/** The segment that follows `Prefix` in each path below it. */
type ChildSegment<R, Prefix extends string> = {
  [K in Key<R>]: K extends `${Prefix}/${infer Segment}/${string}`
    ? Segment
    : K extends `${Prefix}/${infer Segment}`
      ? Segment
      : never;
}[Key<R>];

type StaticSegment<R, Prefix extends string> = Exclude<
  ChildSegment<R, Prefix>,
  `{${string}}` | ""
>;

type ParamName<R, Prefix extends string> =
  ChildSegment<R, Prefix> extends infer S
    ? S extends `{${infer Name}}`
      ? Name
      : never
    : never;

/** The type of parameter `Name` after `Prefix`, from the operations below it. */
type ParamType<R, Prefix extends string, Name extends string> = {
  [K in Key<R>]: K extends
    | `${Prefix}/{${Name}}`
    | `${Prefix}/{${Name}}/${string}`
    ? {
        [M in keyof R[K]]: R[K][M] extends { params: infer P }
          ? Name extends keyof P
            ? P[Name]
            : never
          : never;
      }[keyof R[K]]
    : never;
}[Key<R>];

type ClientNode<R, Prefix extends string> = OperationsOf<
  R,
  Prefix extends "" ? "/" : Prefix
> & {
  [S in StaticSegment<R, Prefix>]: ClientNode<R, `${Prefix}/${S}`>;
} & {
  [N in ParamName<R, Prefix>]: (
    value: ParamType<R, Prefix, N>,
  ) => ClientNode<R, `${Prefix}/{${N}}`>;
};

type OperationsOf<R, Path extends string> = Path extends keyof R
  ? Methods<R[Path]>
  : {};

type Methods<Ops> = {
  [M in keyof Ops & HttpMethod]: Ops[M] extends Operation
    ? M extends "get"
      ? QueryFn<Ops[M]>
      : M extends "delete"
        ? MutationWithoutBodyFn<Ops[M]>
        : MutationWithBodyFn<Ops[M]>
    : never;
} & (Ops extends { get: Operation }
  ? {
      /** Refetches the query everywhere it is used. */
      revalidate: QueryArgs<Ops["get"]> extends [query?: infer Q, ...any[]]
        ? (query?: Q) => Promise<void>
        : never;
    }
  : {});

type RequiredKeys<T> = {
  [K in keyof T]-?: undefined extends T[K] ? never : K;
}[keyof T];

type QueryArgs<Op extends Operation> =
  RequiredKeys<Op["query"]> extends never
    ? [query?: Op["query"], init?: RequestInit]
    : [query: Op["query"], init?: RequestInit];

type QueryFn<Op extends Operation> = (
  ...args: QueryArgs<Op>
) => Promise<Op["response"]> & Observable<Op["response"]>;

type MutationWithoutBodyFn<Op extends Operation> = (
  ...args: QueryArgs<Op>
) => Promise<Op["response"]> & Revalidating<Op["response"]>;

type MutationInit<Op extends Operation> =
  RequiredKeys<Op["query"]> extends never
    ? [init?: RequestInit & { query?: Op["query"] }]
    : [init: RequestInit & { query: Op["query"] }];

type MutationWithBodyFn<Op extends Operation> = (
  ...args: undefined extends Op["body"]
    ? [body?: Op["body"] | FormData, ...MutationInit<Op>]
    : [body: Op["body"] | FormData, ...MutationInit<Op>]
) => Promise<Op["response"]> & Revalidating<Op["response"]>;
