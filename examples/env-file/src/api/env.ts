import { defineHandler, TResponse } from "@toapi/server";
import { z } from "zod";

export const GET = defineHandler(
  {
    authorize: () => true,
    response: z.object({ foo: z.string().nullable() }),
  },
  async () => {
    return TResponse.json({ foo: process.env.FOO ?? null });
  },
);
