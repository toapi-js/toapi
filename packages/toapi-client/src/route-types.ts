import type { Observable } from "@toapi/common";

/** The type of a node's `get`, e.g. to pass a route as a prop. */
export type GetRoute<R, Q = undefined> = Q extends undefined
  ? (query?: {}, req?: RequestInit) => Promise<R> & Observable<R>
  : (query: Q, req?: RequestInit) => Promise<R> & Observable<R>;
