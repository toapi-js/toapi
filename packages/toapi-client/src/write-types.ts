/// <reference types="node" />
import { readFile, writeFile } from "node:fs/promises";
import { generateTypes } from "./codegen.js";

/** `openapi.json` → `openapi.d.json.ts` */
export function typesPath(documentPath: string) {
  return documentPath.replace(/\.json$/, "") + ".d.json.ts";
}

/**
 * Writes the types of the OpenAPI document at `documentPath` next to it, as
 * `<name>.d.json.ts`. Leaves the file alone when it is up to date, so file
 * watchers aren't triggered. Returns whether it was written.
 */
export async function writeTypes(
  documentPath: string,
  document?: unknown,
): Promise<boolean> {
  const doc = document ?? JSON.parse(await readFile(documentPath, "utf8"));
  const out = typesPath(documentPath);
  const contents = generateTypes(doc);
  const existing = await readFile(out, "utf8").catch(() => undefined);
  if (existing === contents) return false;
  await writeFile(out, contents);
  return true;
}
