#!/usr/bin/env node
/// <reference types="node" />
import { typesPath, writeTypes } from "./write-types.js";

const usage = `Usage: toapi-client types <openapi.json>...

Writes <name>.d.json.ts next to each OpenAPI document, so that
\`import openapi from "./openapi.json"\` is typed (with
"allowArbitraryExtensions" and "resolveJsonModule" in tsconfig.json).`;

const [command, ...files] = process.argv.slice(2);

if (command !== "types" || files.length === 0) {
  console.error(usage);
  process.exit(command === "--help" || command === "-h" ? 0 : 1);
}

for (const file of files) {
  const written = await writeTypes(file);
  console.log(`${written ? "wrote" : "unchanged"} ${typesPath(file)}`);
}
