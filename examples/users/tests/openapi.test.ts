/**
 * openapi.json and the types next to it are committed, so the clients can be
 * built from them and API changes show up in reviews. `pnpm dev` keeps them
 * up to date; this test fails when they are out of date. Run it with
 * `UPDATE_OPENAPI=1` to rewrite them.
 */
import { readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { generateTypes } from "@toapi/client/codegen";
import { generateOpenAPISchema } from "@toapi/server";
import { expect, test } from "vitest";
import { api } from "../src/api.ts";

const root = path.resolve(import.meta.dirname, "..");
const rustDocument = path.resolve(
  root,
  "../../rust/examples/users-server/openapi.json",
);

async function check(file: string, expected: string) {
  if (process.env.UPDATE_OPENAPI) {
    await writeFile(file, expected);
    return;
  }
  const actual = await readFile(file, "utf8").catch(() => "");
  expect(
    actual === expected,
    `${path.relative(root, file)} is out of date, run \`pnpm dev\` or \`UPDATE_OPENAPI=1 pnpm test\``,
  ).toBe(true);
}

test("openapi.json is up to date", async () => {
  const document = await generateOpenAPISchema(api);
  await check(
    path.join(root, "openapi.json"),
    JSON.stringify(document, null, 2) + "\n",
  );
  await check(path.join(root, "openapi.d.json.ts"), generateTypes(document));
});

test("the types of the Rust server's openapi.json are up to date", async () => {
  const document = JSON.parse(await readFile(rustDocument, "utf8"));
  await check(
    rustDocument.replace(/\.json$/, ".d.json.ts"),
    generateTypes(document),
  );
});
