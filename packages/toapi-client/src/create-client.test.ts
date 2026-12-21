import {
  createRequestHandler,
  defineApi,
  defineHandler,
  TResponse,
} from "@toapi/server";
import { describe, expect, test } from "vitest";
import { z } from "zod/v4";
import { buildTree, createClient } from "./create-client.js";

const document = {
  openapi: "3.1.0",
  paths: {
    "/": { get: {} },
    "/users": { get: {}, post: {} },
    "/users/{id}": { get: {}, put: {}, delete: {} },
    "/users/{id}/posts/{postId}": { get: {} },
  },
};

function recordingClient() {
  const calls: { method: string; url: string; body?: unknown }[] = [];
  const client: any = createClient(document, "http://api.test/api/", {
    invalidationsUrl: false,
    fetch: async (url, init) => {
      calls.push({
        method: init.method ?? "GET",
        url,
        body: init.body ? JSON.parse(init.body as string) : undefined,
      });
      return Response.json({ ok: true });
    },
  });
  return { client, calls };
}

describe("createClient", () => {
  test("static segments are properties, parameters are functions", async () => {
    const { client, calls } = recordingClient();
    await client.get();
    await client.users.get({ limit: 10, cursor: undefined, after: null });
    await client.users.id(7).get();
    await client.users.id("a b/c").posts.postId(3).get();
    expect(calls.map((call) => call.url)).toEqual([
      "http://api.test/api/",
      "http://api.test/api/users?limit=10",
      "http://api.test/api/users/7",
      "http://api.test/api/users/a%20b%2Fc/posts/3",
    ]);
  });

  test("mutations send the body and the query", async () => {
    const { client, calls } = recordingClient();
    await client.users.post({ name: "Ada" }, { query: { notify: true } });
    await client.users.id(1).put({ name: "Ada" });
    await client.users.id(1).delete();
    expect(calls).toEqual([
      {
        method: "POST",
        url: "http://api.test/api/users?notify=true",
        body: { name: "Ada" },
      },
      {
        method: "PUT",
        url: "http://api.test/api/users/1",
        body: { name: "Ada" },
      },
      { method: "DELETE", url: "http://api.test/api/users/1" },
    ]);
  });

  test("only the methods of the document exist", () => {
    const { client } = recordingClient();
    expect(client.users.patch).toBeUndefined();
    expect(client.users.id(1).post).toBeUndefined();
    expect(client.posts).toBeUndefined();
    expect(typeof client.users.revalidate).toBe("function");
  });

  test("different parameter names at the same position fail", () => {
    expect(() =>
      buildTree({
        openapi: "3.1.0",
        paths: {
          "/users/{id}": { get: {} },
          "/users/{name}/posts": { get: {} },
        },
      }),
    ).toThrow(
      "`/users/{id}` and `/users/{name}` use different parameter names at the same position",
    );
  });

  test("segments named like a method fail", () => {
    expect(() =>
      buildTree({
        openapi: "3.1.0",
        paths: { "/users": { get: {} }, "/users/{get}": { get: {} } },
      }),
    ).toThrow(
      "the segment `get` after `/users` would clash with the `get` method",
    );
  });

  test("runs against a Toapi server through its OpenAPI document", async () => {
    const api = defineApi({ oas: { title: "Test", version: "1" } }).route(
      "/numbers/:n",
      {
        GET: defineHandler(
          {
            authorize: () => true,
            params: { n: z.coerce.number().pipe(z.int()) },
            response: z.object({ double: z.int() }),
          },
          async (req) => TResponse.json({ double: req.params().n * 2 }),
        ),
      },
    );
    const handler = createRequestHandler(api, { basePath: "/api" });
    const openapi = await (
      await handler(new Request("http://api.test/api/__tapi/openapi.json"))
    ).json();
    const client: any = createClient(openapi, "http://api.test/api", {
      invalidationsUrl: false,
      fetch: (url, init) => handler(new Request(url, init)),
    });
    await expect(client.numbers.n(21).get()).resolves.toEqual({ double: 42 });
  });
});
