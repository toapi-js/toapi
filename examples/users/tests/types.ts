/**
 * Compile-time checks of the client types, run by `pnpm typecheck` (`tsc`),
 * like the `compile_fail` doctests of the Rust client.
 */
import { createClient } from "@toapi/client";
import { defineHandler, TResponse } from "@toapi/server";
import rustOpenapi from "../../../rust/examples/users-server/openapi.json";
import {
  createUsersClient,
  type User,
  type UsersClient,
} from "../src/client.ts";

export async function checks(api: UsersClient) {
  const user: User = await api.users.id(1).get();
  const users: User[] = await api.users.get({ limit: 10 });
  await api.users.get();
  await api.users.post({ name: "Ada", role: "admin" });
  await api.users.id(1).put({ name: "Ada", role: "member" });
  const deleted: null = await api.users.id(1).delete();
  await api.users.id(1).revalidate();
  api.users
    .id(1)
    .get()
    .subscribe(() => {});
  const revalidated: User = await api.users.post({ name: "Ada", role: "admin" })
    .revalidated;

  // @ts-expect-error a required body field (`role`) is missing
  await api.users.post({ name: "Ada" });
  // @ts-expect-error `{id}` is a number
  api.users.id("ada");
  // @ts-expect-error there is no `POST /users/{id}`
  api.users.id(1).post;
  // @ts-expect-error only queries can be subscribed to
  api.users.id(1).delete().subscribe;
  // @ts-expect-error `role` is an enum
  await api.users.post({ name: "Ada", role: "owner" });
  // @ts-expect-error there is no `/posts`
  api.posts;

  return { user, users, deleted, revalidated };
}

// the client built from the Rust server's document has the same shape
export const fromRust: UsersClient = createClient(
  rustOpenapi,
  "http://localhost",
);
export const fromJs: UsersClient = createUsersClient("http://localhost");

// handlers must declare their response schema, which types the client
export const untyped = defineHandler(
  // @ts-expect-error: `response` is missing
  { authorize: () => true },
  async () => TResponse.json({ ok: true }),
);
