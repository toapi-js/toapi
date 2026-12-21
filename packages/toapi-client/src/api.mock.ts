import { z } from "zod/v4";
import { defineApi, defineHandler } from "@toapi/server";
import { TResponse, HttpError, ndjson, type Logger } from "@toapi/common";
import { beforeEach, vi } from "vitest";

const book = z.object({ id: z.string(), title: z.string() });

const method = z.object({ method: z.string() });

const logError = vi.fn();
beforeEach(() => {
  logError.mockClear();
});
export const mockLogger: Logger = { error: logError };

export const api = defineApi({
  logger: mockLogger,
})
  .route("/books", {
    GET: defineHandler(
      { authorize: () => true, response: z.array(book) },
      async () =>
        TResponse.json([
          { id: "1", title: "Book 1" },
          { id: "2", title: "Book 2" },
        ]),
    ),
    POST: defineHandler(
      {
        authorize: () => true,
        body: book,
        response: book,
      },
      async (req) => TResponse.json(await req.data()),
    ),
  })
  .route("/books/:id", {
    GET: defineHandler(
      {
        params: { id: z.string() },
        query: { test: z.string() },
        authorize: () => true,
        response: book,
      },
      async (req) =>
        TResponse.json({
          id: req.params().id,
          title: `Book ${req.params().id}`,
        }),
    ),
  })
  .route("/movies/:id", {
    GET: defineHandler(
      {
        params: { id: z.string() },
        query: { test: z.string() },
        authorize: () => true,
        response: book,
      },
      async (req) =>
        TResponse.json(
          {
            id: req.params().id,
            title: `Movie ${req.params().id}`,
          },
          {
            cache: {
              tags: ["movies"],
            },
          },
        ),
    ),
  })
  .route("/movies", {
    POST: defineHandler(
      {
        body: book,
        authorize: () => true,
        response: book,
      },
      async (req) =>
        TResponse.json(await req.data(), { cache: { tags: ["movies"] } }),
    ),
  })
  .route("/formData", {
    POST: defineHandler(
      {
        authorize: () => true,
        response: z.record(z.string(), z.string()),
      },
      async (req) => {
        const data: Record<string, string> = {};
        for (const [key, value] of await req.formData()) {
          if (typeof value === "string") {
            data[key] = value;
          }
        }
        return TResponse.json(data, { cache: { tags: ["movies"] } });
      },
    ),
  })
  .route("/authorized", {
    GET: defineHandler(
      {
        authorize: (req) => {
          const header = req.headers.get("Authorization");
          return header === "Bearer token";
        },
        response: z.object({ authorized: z.boolean() }),
      },
      async () => TResponse.json({ authorized: true }),
    ),
  })
  .route("/files/*path", {
    GET: defineHandler(
      {
        params: { path: z.string() },
        authorize: () => true,
        response: z.object({ path: z.string(), message: z.string() }),
      },
      async (req) =>
        TResponse.json({
          path: req.params().path,
          message: `Accessing file: ${req.params().path}`,
        }),
    ),
  })
  .route("/wildcard/*", {
    GET: defineHandler(
      {
        authorize: () => true,
        response: z.object({ pathname: z.string() }),
      },
      async (req) => TResponse.json({ pathname: req.url }),
    ),
  })
  .route("/method", {
    GET: defineHandler(
      {
        authorize: () => true,
        response: method,
      },
      async () => TResponse.json({ method: "GET" }),
    ),
    POST: defineHandler(
      {
        authorize: () => true,
        response: method,
      },
      async () => TResponse.json({ method: "POST" }),
    ),
    PUT: defineHandler(
      {
        authorize: () => true,
        response: method,
      },
      async () => TResponse.json({ method: "PUT" }),
    ),
    PATCH: defineHandler(
      {
        authorize: () => true,
        response: method,
      },
      async () => TResponse.json({ method: "PATCH" }),
    ),
    DELETE: defineHandler(
      {
        authorize: () => true,
        response: method,
      },
      async () => TResponse.json({ method: "DELETE" }),
    ),
  })
  .route("/error/not-found", {
    GET: defineHandler(
      {
        authorize: () => true,
        response: z.never(),
      },
      async () => {
        throw new HttpError(404, "Not Found");
      },
    ),
  })
  .route("/cached", {
    GET: defineHandler(
      { authorize: () => true, response: z.object({ data: z.string() }) },
      async () =>
        TResponse.json(
          { data: "cached" },
          { cache: { tags: ["cached"], ttl: 60 } },
        ),
    ),
  })
  .route("/stream", {
    GET: defineHandler(
      {
        authorize: () => true,
        response: ndjson(z.object({ value: z.number() })),
      },
      async () => {
        async function* stream() {
          for (let i = 0; i < 5; i++) {
            yield { value: i };
          }
        }
        return TResponse.ndjson(stream());
      },
    ),
  })
  .route("/optionalQuery", {
    GET: defineHandler(
      {
        query: {
          optional: z.string().optional(),
        },
        authorize: () => true,
        response: z.object({ optional: z.string().optional() }),
      },
      async (req) => {
        const query = req.query();
        return TResponse.json(query.optional === undefined ? {} : query);
      },
    ),
  });
