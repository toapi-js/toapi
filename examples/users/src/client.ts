/**
 * The users API client, built from openapi.json at runtime. Its types come
 * from openapi.d.json.ts, which the dev server writes next to it.
 */
import { createClient } from "@toapi/client";
import openapi from "../openapi.json";

export function createUsersClient(
  apiUrl: string,
  options?: Parameters<typeof createClient>[2],
) {
  return createClient(openapi, apiUrl, options);
}

export type UsersClient = ReturnType<typeof createUsersClient>;
export type { NewUser, Role, User } from "../openapi.json";
