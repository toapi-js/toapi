import { defineHandler, TResponse } from "@toapi/server";
import { db } from "../db";
import { z } from "zod";

// a row of the todos table
const row = z.object({
  id: z.number(),
  text: z.string(),
  done: z.number().transform(Boolean),
});

export const Todo = z
  .object({ id: z.number(), text: z.string(), done: z.boolean() })
  .meta({ id: "Todo" });

export const GET = defineHandler(
  {
    authorize: () => true,
    response: Todo.array(),
  },
  async () => {
    const todos = row.array().parse(db.prepare("SELECT * FROM todos").all());
    return TResponse.json(todos, { cache: { tags: ["todos"] } });
  },
);

export const POST = defineHandler(
  {
    authorize: () => true,
    response: z.void(),
  },
  async (req) => {
    const formData = await req.formData();
    const text = z.string().min(1).parse(formData.get("text"));
    db.prepare("INSERT INTO todos (text, done) VALUES (?, ?)").run(text, 0);
    return TResponse.void({ cache: { tags: ["todos"] } });
  },
);
