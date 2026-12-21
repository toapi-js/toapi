import { defineHandler, TResponse } from "@toapi/server";
import { z } from "zod";

export const Contact = z
  .object({
    id: z.string(),
    name: z.string(),
    email: z.string(),
    phone: z.string(),
  })
  .meta({ id: "Contact" });
export type Contact = z.infer<typeof Contact>;

let nextId = 1;
export const contactsMap = new Map<string, Contact>();

export const GET = defineHandler(
  {
    authorize: () => true,
    response: Contact.array(),
  },
  async () => {
    const contacts = Array.from(contactsMap.values());
    return TResponse.json(contacts, {
      cache: { tags: ["contacts"], ttl: 60 },
    });
  },
);

export const POST = defineHandler(
  {
    authorize: () => true,
    body: z.object({
      name: z.string().min(1),
      email: z.string().min(1),
      phone: z.string().optional().default(""),
    }),
    response: Contact,
  },
  async (req) => {
    const data = await req.data();
    const id = String(nextId++);
    const contact: Contact = { id, ...data };
    contactsMap.set(id, contact);
    return TResponse.json(contact, {
      cache: { tags: ["contacts"] },
    });
  },
);

export const DELETE = defineHandler(
  {
    authorize: () => true,
    response: z.void(),
  },
  async () => {
    const ids = Array.from(contactsMap.keys());
    contactsMap.clear();
    return TResponse.void({
      cache: { tags: ["contacts", ...ids.map((id) => `contact:${id}`)] },
    });
  },
);
