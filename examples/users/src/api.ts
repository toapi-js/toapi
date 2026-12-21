/**
 * The example API, the same as `rust/examples/users-server`. `api` is the
 * single definition: it serves requests and produces `openapi.json`, from
 * which the clients are built.
 */
import { InMemoryCache } from "@toapi/cache/in-memory-cache";
import {
  defineApi,
  defineHandler,
  HttpError,
  type TRequest,
  TResponse,
} from "@toapi/server";
import { z } from "zod";

export const Role = z.enum(["admin", "member"]).meta({ id: "Role" });

export const User = z
  .object({
    id: z.int().min(0),
    name: z.string(),
    role: Role,
  })
  .meta({ id: "User" });
export type User = z.infer<typeof User>;

export const NewUser = z
  .object({
    name: z.string(),
    role: Role,
  })
  .meta({ id: "NewUser" });

const params = { id: z.coerce.number().pipe(z.int().min(0)) };

/** The signed in user, from `Authorization: Bearer <name>`. */
function signedIn(req: TRequest<never, any, any, never>) {
  const name = req.headers.get("Authorization")?.match(/^Bearer (.+)$/)?.[1];
  return name ? { name } : null;
}

const users = new Map<number, User>();
let nextId = 0;

/** Clears the in-memory database, for tests. */
export function reset() {
  users.clear();
  nextId = 0;
}

export const api = defineApi({
  oas: { title: "Users", version: "1.0.0" },
  cache: new InMemoryCache(),
  revalidationStream: { throttleTimeout: 50 },
})
  .route("/users", {
    GET: defineHandler(
      {
        authorize: () => true,
        query: {
          limit: z.coerce
            .number()
            .pipe(z.int().min(0))
            .optional()
            .meta({ description: "Maximum number of users to return." }),
        },
        response: z.array(User),
      },
      async (req) => {
        const { limit = Infinity } = req.query();
        return TResponse.json(Array.from(users.values()).slice(0, limit), {
          cache: { tags: ["users"] },
        });
      },
    ),
    POST: defineHandler(
      { authorize: signedIn, body: NewUser, response: User },
      async (req) => {
        req.auth();
        const id = ++nextId;
        const user = { id, ...(await req.data()) };
        users.set(id, user);
        return TResponse.json(user, { cache: { tags: ["users"] } });
      },
    ),
  })
  // before `/users/:id`, which would match it too
  .route("/users/stream", {
    GET: defineHandler(
      {
        authorize: () => true,
        query: {
          limit: z.coerce
            .number()
            .pipe(z.int().min(0))
            .optional()
            .meta({ description: "Maximum number of users to return." }),
        },
        stream: User,
      },
      async (req) => {
        const { limit = Infinity } = req.query();
        const list = Array.from(users.values()).slice(0, limit);
        // the users as NDJSON, one per line, like the Rust server's `Ndjson`
        async function* stream() {
          yield* list;
        }
        return TResponse.ndjson(stream(), { cache: { tags: ["users"] } });
      },
    ),
  })
  .route("/users/:id", {
    GET: defineHandler(
      { authorize: () => true, params, response: User },
      async (req) => {
        const { id } = req.params();
        const user = users.get(id);
        if (!user) throw new HttpError(404, "Not Found");
        return TResponse.json(user, { cache: { tags: [`user:${id}`] } });
      },
    ),
    PUT: defineHandler(
      { authorize: signedIn, params, body: NewUser, response: User },
      async (req) => {
        const { id } = req.params();
        const user = users.get(id);
        if (!user) throw new HttpError(404, "Not Found");
        Object.assign(user, await req.data());
        return TResponse.json(user, {
          cache: { tags: ["users", `user:${id}`] },
        });
      },
    ),
    DELETE: defineHandler(
      { authorize: signedIn, params, response: z.null() },
      async (req) => {
        const { id } = req.params();
        if (!users.delete(id)) throw new HttpError(404, "Not Found");
        return TResponse.json(null, {
          cache: { tags: ["users", `user:${id}`] },
        });
      },
    ),
  });
