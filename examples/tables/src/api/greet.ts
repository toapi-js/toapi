import { defineHandler, TResponse } from "@toapi/server";
import { z } from "zod";

export const GET = defineHandler(
  {
    authorize: () => true,
    query: {
      who: z.string(),
    },
    response: z.object({ message: z.string() }),
  },
  async (req) => {
    const { who } = req.query();
    return TResponse.json({ message: `Hello, ${who}!` });
  },
);
