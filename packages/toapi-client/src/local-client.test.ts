import { createRequestHandler } from "@toapi/server";
import { describe, expect, test } from "vitest";
import { api } from "./api.mock.js";
import { createClient } from "./create-client.js";
import { openapi } from "./test-client.mock.js";

describe("local client", () => {
  test("handles most basic request", async () => {
    const handler = createRequestHandler(api);
    const client = createClient(openapi, "http://localhost", {
      fetch: (url, init) => handler(new Request(url, init)),
    });

    await expect(client.books.get()).resolves.toBeTruthy();
  });
});
