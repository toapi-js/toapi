/**
 * The TypeScript client against the TypeScript and the Rust server, built
 * from the OpenAPI document of each. The Rust client runs against both
 * servers in `rust/examples/users-client/tests/e2e.rs`.
 */
import { createClient, HttpError } from "@toapi/client";
import { afterEach, describe, expect, test } from "vitest";
import rustOpenapi from "../../../rust/examples/users-server/openapi.json";
import openapi from "../openapi.json";
import type { UsersClient } from "../src/client.ts";
import {
  type RunningServer,
  type ServerName,
  servers,
  startServer,
} from "./servers.ts";

const documents = {
  "TypeScript server's openapi.json": openapi,
  "Rust server's openapi.json": rustOpenapi,
};

const running: RunningServer[] = [];
const aborts: AbortController[] = [];

afterEach(() => {
  for (const abort of aborts.splice(0)) abort.abort();
  for (const server of running.splice(0)) server.stop();
});

/** `fetch` signed in as `user`, keeping cookies like a browser. */
function fetchAs(user?: string) {
  const cookies = new Map<string, string>();
  return async (url: string, init: RequestInit) => {
    const headers = new Headers(init.headers);
    if (user) headers.set("Authorization", `Bearer ${user}`);
    if (cookies.size > 0) {
      headers.set(
        "Cookie",
        Array.from(cookies, ([name, value]) => `${name}=${value}`).join("; "),
      );
    }
    const res = await fetch(url, { ...init, headers });
    for (const cookie of res.headers.getSetCookie()) {
      const [pair = ""] = cookie.split(";");
      const index = pair.indexOf("=");
      cookies.set(pair.slice(0, index), pair.slice(index + 1));
    }
    return res;
  };
}

function waitFor<T>(
  observable: { subscribe(callback: (value: Promise<T>) => void): () => void },
  predicate: (value: T) => boolean,
) {
  return new Promise<T>((resolve, reject) => {
    const timeout = setTimeout(
      () => reject(new Error("timed out waiting for the subscription")),
      5000,
    );
    const unsubscribe = observable.subscribe(async (promise) => {
      const value = await promise;
      if (predicate(value)) {
        clearTimeout(timeout);
        unsubscribe();
        resolve(value);
      }
    });
  });
}

for (const [serverName, server] of Object.entries(servers) as [
  ServerName,
  unknown,
][]) {
  for (const [documentName, document] of Object.entries(documents)) {
    describe.skipIf(!server)(
      `TypeScript client built from the ${documentName} → ${serverName} server`,
      () => {
        async function setup() {
          const server = await startServer(serverName);
          running.push(server);
          const client = (user?: string): UsersClient => {
            const abort = new AbortController();
            aborts.push(abort);
            return createClient(document, server.url, {
              fetch: fetchAs(user),
              invalidationsUrl: `${server.url}/__tapi/invalidations`,
              signal: abort.signal,
            }) as UsersClient;
          };
          return { client };
        }

        test("queries and mutations", async () => {
          const { client } = await setup();
          const api = client("alice");

          const alice = await api.users.post({ name: "Alice", role: "admin" });
          expect(alice).toMatchObject({ name: "Alice", role: "admin" });

          await expect(api.users.id(alice.id).get()).resolves.toEqual(alice);

          const renamed = await api.users
            .id(alice.id)
            .put({ name: "Alicia", role: "member" });
          expect(renamed.name).toBe("Alicia");

          // the PUT invalidated `user:{id}`, so this isn't served from the cache
          await expect(api.users.id(alice.id).get()).resolves.toEqual(renamed);
          await expect(api.users.get({ limit: 10 })).resolves.toEqual([
            renamed,
          ]);

          await api.users.id(alice.id).delete();
          const error = await api.users
            .id(alice.id)
            .get()
            .catch((error: unknown) => error);
          expect(error).toBeInstanceOf(HttpError);
          expect((error as HttpError).status).toBe(404);
        });

        test("query parameters", async () => {
          const { client } = await setup();
          const api = client("alice");
          const dora = await api.users.post({ name: "Dora", role: "member" });
          await api.users.post({ name: "Eve", role: "member" });

          await expect(api.users.get({ limit: 1 })).resolves.toEqual([dora]);
          await expect(api.users.get()).resolves.toHaveLength(2);
        });

        test("streamed responses", async () => {
          const { client } = await setup();
          const api = client("alice");
          const dora = await api.users.post({ name: "Dora", role: "member" });
          const eve = await api.users.post({ name: "Eve", role: "member" });

          const users = await api.users.stream.get();
          await expect(Array.fromAsync(users)).resolves.toEqual([dora, eve]);
          const limited = await api.users.stream.get({ limit: 1 });
          await expect(Array.fromAsync(limited)).resolves.toEqual([dora]);

          // a client with an empty cache gets the server's cached stream
          const cached = await client("bob").users.stream.get();
          await expect(Array.fromAsync(cached)).resolves.toEqual([dora, eve]);
        });

        test("an unauthorized mutation is a 401", async () => {
          const { client } = await setup();
          const error = await client()
            .users.post({ name: "Mallory", role: "admin" })
            .catch((error: unknown) => error);
          expect(error).toBeInstanceOf(HttpError);
          expect((error as HttpError).status).toBe(401);
        });

        test("subscriptions follow the client's own mutations", async () => {
          const { client } = await setup();
          const api = client("alice");

          const users = api.users.get();
          await expect(users).resolves.toEqual([]);

          const updated = waitFor(users, (users) => users.length === 1);
          const bob = await api.users.post({ name: "Bob", role: "member" })
            .revalidated;
          await expect(updated).resolves.toEqual([bob]);
        });

        test("subscriptions follow other clients through the invalidation stream", async () => {
          const { client } = await setup();
          const alice = client("alice");
          const bob = client("bob");

          const carol = await alice.users.post({
            name: "Carol",
            role: "member",
          });
          const watched = bob.users.id(carol.id).get();
          await expect(watched).resolves.toMatchObject({ name: "Carol" });

          const updated = waitFor(watched, (user) => user.name === "Caroline");
          // give bob's invalidation stream time to connect
          await new Promise((resolve) => setTimeout(resolve, 200));
          await alice.users
            .id(carol.id)
            .put({ name: "Caroline", role: "admin" });
          await expect(updated).resolves.toMatchObject({
            name: "Caroline",
            role: "admin",
          });
        });
      },
    );
  }
}
