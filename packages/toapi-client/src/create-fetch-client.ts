import type {
  Path as BasePath,
  BaseRoute,
  Logger,
  MaybePromise,
  Observable,
} from "@toapi/common";
import { INVALIDATIONS_ROUTE, TAGS_HEADER } from "@toapi/common";
import { buildObservable } from "./build-observable.js";
import { Cache } from "./cache.js";
import type { Client, Revalidating } from "./client-types.js";
import { handleResponse } from "./handle-response.js";
import { listenForInvalidations } from "./invalidation-stream.js";
import { PubSub } from "./pub-sub.js";

const globalFetch = fetch;

export interface Options {
  fetch?: (url: string, init: RequestInit) => Promise<Response>;
  minTTL?: number;
  maxOverdueTTL?: number;
  logger?: Logger;
  /**
   * The URL of the invalidation stream, or `false` to not listen to it.
   * Defaults to the API's. Outside the browser, the client only listens when
   * it's set explicitly.
   */
  invalidationsUrl?: string | false;
  /** Stops listening to the invalidation stream when aborted. */
  signal?: AbortSignal;
}

const DEFAULT_MIN_TTL = 100;

/** The cache, requests and invalidation stream shared by both clients. */
export function createRuntime(
  apiUrl: string,
  options: Options = {},
): ProxyMethods {
  const fetch = options.fetch ?? globalFetch;

  const minTTL = options?.minTTL ?? DEFAULT_MIN_TTL;

  const pubSub = new PubSub({
    minTTL,
  });

  const cache = new Cache({
    maxOverdueTTL: options.maxOverdueTTL,
    logger: options.logger,
    pubSub,
    minTTL,
  });

  const invalidationsUrl =
    options.invalidationsUrl === false
      ? null
      : (options.invalidationsUrl ?? apiUrl + INVALIDATIONS_ROUTE);

  listenForInvalidations({
    fetch,
    onInvalidate: (tags) => cache.invalidateTags(tags, false),
    onConnect: () => cache.invalidateAll(),
    logger: options.logger,
    invalidationsUrl,
    // an explicitly configured stream is listened to outside the browser too
    alwaysListen: typeof options.invalidationsUrl === "string",
    signal: options.signal,
  });

  function load(url: string, init: RequestInit = {}) {
    return buildObservable({
      fetch,
      url,
      init: {
        method: "GET",
        ...init,
      },
      pubSub,
      cache,
      logger: options.logger,
    });
  }

  async function revalidate(url: string) {
    await cache.invalidateUrl(url, true);
  }

  function mutate(
    method: string,
    url: string,
    data?: FormData | unknown,
    init: RequestInit = {},
  ) {
    const headers = new Headers(init.headers);

    if (!(data instanceof FormData) && !headers.has("Content-Type")) {
      headers.set("Content-Type", "application/json");
    }

    const response = fetch(url, {
      method,
      body:
        typeof data === "undefined"
          ? undefined
          : data instanceof FormData
            ? data
            : JSON.stringify(data),
      ...init,
      headers,
    });

    const body = response.then(handleResponse).catch(async (error) => {
      await options?.logger?.error?.(error);
      throw error;
    });

    const revalidated = response.then((res) =>
      cache.invalidateTags(
        res.headers.get(TAGS_HEADER)?.split(" ") ?? [],
        true,
      ),
    );

    return Object.defineProperty(body, "revalidated", {
      get: async () => {
        const [data] = await Promise.all([body, revalidated]);

        return data;
      },
    }) as Promise<any> & Revalidating<any>;
  }

  return { load, mutate, revalidate };
}

/**
 * @deprecated Build the client from the API's OpenAPI document with
 * `createClient(openapi, apiUrl)` instead, which works for Rust servers too
 * and takes path parameters as functions (`client.users.id(123)` instead of
 * `client.users["123"]`). `createFetchClient` will be removed in a future
 * major version.
 */
export function createFetchClient<
  Routes extends Record<BasePath, MaybePromise<BaseRoute>>,
>(apiUrl: string, options: Options = {}) {
  const methods = createRuntime(apiUrl, options);

  return new Proxy(() => {}, {
    get(_target, prop: string) {
      return createProxy(methods, apiUrl, prop);
    },
  }) as unknown as Client<Routes>;
}

export interface ProxyMethods {
  load(url: string, init?: RequestInit): Promise<unknown> & Observable<unknown>;
  revalidate(url: string): Promise<void>;
  mutate(
    method: string,
    url: string,
    data: FormData | unknown,
    init?: RequestInit,
  ): Promise<unknown> & Revalidating<unknown>;
}

export function buildUrl(baseUrl: string, query: unknown) {
  if (!query || typeof query !== "object") return baseUrl;
  const searchParams = new URLSearchParams();
  for (const [key, value] of Object.entries(query)) {
    if (value === undefined || value === null) continue;
    searchParams.append(key, value as string);
  }
  return searchParams.size > 0 ? baseUrl + "?" + searchParams : baseUrl;
}

function createProxy(methods: ProxyMethods, baseUrl: string, lastProp: string) {
  return new Proxy(() => {}, {
    get(_target, prop: string | symbol) {
      if (typeof prop === "symbol") {
        if (prop === Symbol.toPrimitive) {
          return function toPrimitive() {
            return `[TApi Route ${baseUrl}/${lastProp}]`;
          };
        }
        return undefined;
      }
      return createProxy(methods, baseUrl + "/" + lastProp, prop);
    },
    apply(_target, _thisArg, args) {
      switch (lastProp) {
        case "revalidate": {
          return methods.revalidate(buildUrl(baseUrl, args[0]));
        }
        case "get": {
          return methods.load(buildUrl(baseUrl, args[0]), args[1]);
        }
        case "delete": {
          return methods.mutate(
            "DELETE",
            buildUrl(baseUrl, args[0]),
            undefined,
            args[1],
          );
        }
        case "post":
        case "put":
        case "patch": {
          return methods.mutate(
            lastProp.toUpperCase(),
            buildUrl(baseUrl, args[1]?.query),
            args[0],
            args[1],
          );
        }

        default:
          throw new Error(`Tapi: Unsupported method: ${lastProp}`);
      }
    },
  });
}
