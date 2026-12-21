import { defineApi, defineHandler, TResponse } from "@toapi/server";
import { z } from "zod";

export const api = defineApi()
  .route("/greet", {
    GET: defineHandler(
      {
        authorize: () => true,
        query: { name: z.string().optional() },
        response: z.object({ greeting: z.string() }),
      },
      async (req) => {
        const { name = "world" } = req.query();
        return TResponse.json({ greeting: `hello, ${name}` });
      },
    ),
  })
  .route("/whoami", {
    GET: defineHandler(
      {
        authorize: () => true,
        response: z.object({
          foo: z.string().nullable(),
          bar: z.string().nullable(),
        }),
      },
      async () => {
        return TResponse.json({
          foo: process.env.FOO ?? null,
          bar: process.env.BAR ?? null,
        });
      },
    ),
  });
