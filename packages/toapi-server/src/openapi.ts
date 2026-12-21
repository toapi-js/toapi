import { createDocument } from "zod-openapi";
import z from "zod/v4";
import type { MaybePromise } from "@toapi/common";
import type { Path } from "@toapi/common";
import type { BaseRoute } from "@toapi/common";
import { ApiDefinition } from "./define-api.js";

interface Options {
  info?: {
    title: string;
    version: string;
  };
}

const METHODS = ["GET", "POST", "PUT", "PATCH", "DELETE"] as const;

/**
 * Generates the OpenAPI 3.2 document for an API.
 *
 * The document is what the clients are built from, the TypeScript client as
 * well as the Rust one, so it follows the same conventions as the Rust server:
 *
 * - paths use `{param}` placeholders
 * - path and query parameters are described by the type they are parsed
 *   into (`z.coerce.number().pipe(z.int())` is an `integer`), not by the
 *   strings they arrive as
 * - request bodies are required
 * - streamed responses (`schema.stream`) are `application/x-ndjson` with an
 *   `itemSchema`
 * - schemas with an `id` in their zod metadata become
 *   `#/components/schemas/<id>` references
 */
export async function generateOpenAPISchema(
  apiDefinition: ApiDefinition<Record<Path, MaybePromise<BaseRoute>>>,
  options: Options = {},
): Promise<ReturnType<typeof createDocument>> {
  const info = options.info ??
    apiDefinition.oas ?? { title: "API", version: "0.0.0" };

  const paths: Record<string, Record<string, unknown>> = {};
  for (const [path, routePromise] of Object.entries(apiDefinition.routes)) {
    const route = (await routePromise) as BaseRoute;
    const item: Record<string, unknown> = {};
    for (const method of METHODS) {
      const handler = route[method];
      if (!handler || typeof handler !== "object" || !("schema" in handler)) {
        continue;
      }
      const schema = handler.schema;
      const parameters = [
        ...parameterList("path", schema.params),
        // path parameters without a schema are strings
        ...pathParamNames(path)
          .filter((name) => !schema.params || !(name in schema.params))
          .map((name) => ({
            name,
            in: "path",
            required: true,
            schema: { type: "string" },
          })),
        ...parameterList("query", schema.query),
      ];
      item[method.toLowerCase()] = {
        ...(parameters.length > 0 ? { parameters } : {}),
        ...(schema.body
          ? {
              requestBody: {
                required: true,
                content: { "application/json": { schema: schema.body } },
              },
            }
          : {}),
        responses: {
          "200": schema.stream
            ? // `TResponse.ndjson()`: OpenAPI 3.2's sequential media types
              {
                description: "OK",
                content: {
                  "application/x-ndjson": { itemSchema: schema.stream },
                },
              }
            : isVoid(schema.response)
            ? // `TResponse.void()`: no content
              { description: "OK" }
            : {
                description: "OK",
                content: {
                  "application/json": { schema: schema.response ?? z.any() },
                },
              },
        },
      };
    }
    paths[transformPath(path)] = item;
  }

  return createDocument({
    openapi: "3.2.0",
    info: { ...info },
    paths: paths as any,
  });
}

function parameterList(
  location: "path" | "query",
  shape: Record<string, z.ZodType> | undefined,
) {
  if (!shape) return [];
  return Object.entries(shape).map(([name, schema]) => {
    const required =
      location === "path" || !schema.safeParse(undefined).success;
    const { $schema: _, ...jsonSchema } = z.toJSONSchema(schema, {
      io: "output",
      unrepresentable: "any",
    }) as Record<string, unknown>;
    return {
      name,
      in: location,
      required,
      ...(typeof jsonSchema.description === "string"
        ? { description: jsonSchema.description }
        : {}),
      schema: jsonSchema,
    };
  });
}

function isVoid(schema: z.ZodType | undefined) {
  const type = (schema as any)?._zod?.def?.type;
  return type === "void" || type === "undefined";
}

function pathParamNames(path: string) {
  return Array.from(path.matchAll(/[:*](\w+)/g), (match) => match[1]!);
}

export function transformPath(path: string) {
  return path
    .split("/")
    .map((segment) =>
      segment.replace(/^:(.+)$/, "{$1}").replace(/^\*(.+)$/, "{$1}"),
    )
    .join("/");
}
