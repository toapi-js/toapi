/**
 * Generates the types of an OpenAPI document as an `openapi.d.json.ts` file,
 * which TypeScript (with `allowArbitraryExtensions`) uses for
 * `import openapi from "./openapi.json"`.
 */

import { pascalCase as toPascalCase } from "change-case";

type Schema = Record<string, any> | boolean;

const HTTP_METHODS = ["get", "post", "put", "patch", "delete"] as const;

/**
 * `user-groups` / `userGroups` → `UserGroups`, with `change-case`, like the
 * Rust generator's type names (which use `heck`).
 */
export function pascalCase(name: string) {
  const result = toPascalCase(name);
  return /^[0-9]/.test(result) ? `T${result}` : result || "T";
}

function propertyKey(name: string) {
  return /^[A-Za-z_$][A-Za-z0-9_$]*$/.test(name) ? name : JSON.stringify(name);
}

function comment(schema: Schema, indent: string) {
  if (typeof schema !== "object" || typeof schema.description !== "string") {
    return "";
  }
  const lines = schema.description.replaceAll("*/", "*\\/").split("\n");
  if (lines.length === 1) return `${indent}/** ${lines[0]} */\n`;
  return `${indent}/**\n${lines.map((l: string) => `${indent} * ${l}`).join("\n")}\n${indent} */\n`;
}

function union(types: string[]) {
  const unique = [...new Set(types)];
  if (unique.length === 0) return "never";
  return unique.join(" | ");
}

function wrap(type: string) {
  return /[|&]/.test(type) ? `(${type})` : type;
}

/** The TypeScript type of a JSON schema. */
export function schemaType(schema: Schema | undefined, indent = ""): string {
  if (schema === undefined || schema === true) return "unknown";
  if (schema === false) return "never";

  let type = baseType(schema, indent);
  if (schema.nullable === true) type = union([type, "null"]);
  return type;
}

function baseType(schema: Record<string, any>, indent: string): string {
  if (typeof schema.$ref === "string") {
    const name = schema.$ref.match(/^#\/components\/schemas\/(.+)$/)?.[1];
    return name ? pascalCase(decodeURIComponent(name)) : "unknown";
  }
  if ("const" in schema) return JSON.stringify(schema.const);
  if (Array.isArray(schema.enum)) {
    return union(schema.enum.map((value: unknown) => JSON.stringify(value)));
  }
  for (const key of ["anyOf", "oneOf"]) {
    if (Array.isArray(schema[key])) {
      return union(schema[key].map((s: Schema) => schemaType(s, indent)));
    }
  }
  if (Array.isArray(schema.allOf)) {
    return schema.allOf
      .map((s: Schema) => wrap(schemaType(s, indent)))
      .join(" & ");
  }
  if (Array.isArray(schema.type)) {
    return union(
      schema.type.map((type: string) => baseType({ ...schema, type }, indent)),
    );
  }
  switch (schema.type) {
    case "string":
      return "string";
    case "integer":
    case "number":
      return "number";
    case "boolean":
      return "boolean";
    case "null":
      return "null";
    case "array": {
      if (Array.isArray(schema.prefixItems)) {
        const items = schema.prefixItems.map((s: Schema) =>
          schemaType(s, indent),
        );
        if (schema.items === false) return `[${items.join(", ")}]`;
        return `[${[...items, `...${wrap(schemaType(schema.items, indent))}[]`].join(", ")}]`;
      }
      return `${wrap(schemaType(schema.items, indent))}[]`;
    }
    case "object":
      return objectType(schema, indent);
  }
  if (schema.properties || schema.additionalProperties !== undefined) {
    return objectType(schema, indent);
  }
  return "unknown";
}

function objectType(schema: Record<string, any>, indent: string) {
  const required = new Set<string>(schema.required ?? []);
  const inner = `${indent}  `;
  const lines: string[] = [];
  for (const [name, property] of Object.entries<Schema>(
    schema.properties ?? {},
  )) {
    const optional = required.has(name) ? "" : "?";
    lines.push(
      `${comment(property, inner)}${inner}${propertyKey(name)}${optional}: ${schemaType(property, inner)};`,
    );
  }
  const additional = schema.additionalProperties;
  if (additional !== undefined && additional !== false) {
    lines.push(`${inner}[key: string]: ${schemaType(additional, inner)};`);
  } else if (additional === undefined && lines.length === 0) {
    return "Record<string, unknown>";
  }
  if (lines.length === 0) return "{}";
  return `{\n${lines.join("\n")}\n${indent}}`;
}

function resolveParameter(document: any, parameter: any) {
  if (typeof parameter?.$ref === "string") {
    const name = parameter.$ref.match(/^#\/components\/parameters\/(.+)$/)?.[1];
    return name ? document.components?.parameters?.[name] : undefined;
  }
  return parameter;
}

function parametersType(parameters: any[], indent: string) {
  if (parameters.length === 0) return "{}";
  const inner = `${indent}  `;
  const lines = parameters.map((parameter) => {
    const schema =
      parameter.description && typeof parameter.schema === "object"
        ? { description: parameter.description, ...parameter.schema }
        : parameter.schema;
    const optional = parameter.required ? "" : "?";
    return `${comment(schema ?? {}, inner)}${inner}${propertyKey(parameter.name)}${optional}: ${schemaType(schema, inner)};`;
  });
  return `{\n${lines.join("\n")}\n${indent}}`;
}

function contentType(content: any, indent: string) {
  if (!content || typeof content !== "object") return undefined;
  const json = Object.keys(content).find(
    (type) => type === "application/json" || type.endsWith("+json"),
  );
  if (json) return schemaType(content[json].schema, indent);
  if (content["application/x-ndjson"]) {
    // OpenAPI 3.2's sequential media types describe each line
    const item = content["application/x-ndjson"].itemSchema;
    return `AsyncGenerator<${item ? schemaType(item, indent) : "unknown"}, void, unknown>`;
  }
  if (content["text/plain"]) return "string";
  if (content["multipart/form-data"]) return "FormData";
  return "unknown";
}

function responseType(document: any, operation: any, indent: string) {
  const responses = operation.responses ?? {};
  const status =
    "200" in responses
      ? "200"
      : Object.keys(responses).find((status) => /^2/.test(status));
  if (!status) return "unknown";
  let response = responses[status];
  if (typeof response?.$ref === "string") {
    const name = response.$ref.match(/^#\/components\/responses\/(.+)$/)?.[1];
    response = name ? document.components?.responses?.[name] : undefined;
  }
  return contentType(response?.content, indent) ?? "undefined";
}

function operationType(
  document: any,
  item: any,
  operation: any,
  indent: string,
) {
  const parameters = [
    ...(item.parameters ?? []),
    ...(operation.parameters ?? []),
  ]
    .map((parameter) => resolveParameter(document, parameter))
    .filter(Boolean);
  const inner = `${indent}  `;
  const lines = [
    `${inner}params: ${parametersType(
      parameters.filter((p) => p.in === "path"),
      inner,
    )};`,
    `${inner}query: ${parametersType(
      parameters.filter((p) => p.in === "query"),
      inner,
    )};`,
  ];
  if (operation.requestBody) {
    const body = contentType(operation.requestBody.content, inner) ?? "unknown";
    const optional = operation.requestBody.required ? "" : "?";
    lines.push(`${inner}body${optional}: ${body};`);
  }
  lines.push(`${inner}response: ${responseType(document, operation, inner)};`);
  return `{\n${lines.join("\n")}\n${indent}}`;
}

/** Generates the contents of `openapi.d.json.ts` for an OpenAPI document. */
export function generateTypes(document: any): string {
  const out: string[] = [
    "// @generated by @toapi/client from openapi.json. Do not edit.",
    "",
  ];

  const names = new Map<string, string>();
  for (const [name, schema] of Object.entries<Schema>(
    document.components?.schemas ?? {},
  )) {
    const typeName = pascalCase(name);
    const previous = names.get(typeName);
    if (previous !== undefined) {
      throw new Error(
        `Toapi: \`components/schemas/${previous}\` and \`components/schemas/${name}\` both map to the type name \`${typeName}\``,
      );
    }
    names.set(typeName, name);
    out.push(
      `${comment(schema, "")}export type ${typeName} = ${schemaType(schema)};`,
      "",
    );
  }

  const routes: string[] = [];
  for (const [path, item] of Object.entries<any>(document.paths ?? {})) {
    const operations: string[] = [];
    for (const method of HTTP_METHODS) {
      if (!item?.[method]) continue;
      const operation = item[method];
      const summary = operation.summary ?? operation.description;
      operations.push(
        `${comment({ description: summary }, "    ")}    ${method}: ${operationType(document, item, operation, "    ")};`,
      );
    }
    routes.push(`  ${JSON.stringify(path)}: {\n${operations.join("\n")}\n  };`);
  }
  out.push(
    "export type Routes = {",
    ...routes,
    "};",
    "",
    "/** The OpenAPI document, typed for `createClient` from `@toapi/client`. */",
    'declare const document: { openapi: string; readonly "~routes"?: Routes };',
    "export default document;",
    "",
  );
  return out.join("\n");
}
