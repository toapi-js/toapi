import { z } from "zod/v4";
import {
  createRequestHandler,
  defineApi,
  defineHandler,
  PubSub,
} from "@toapi/server";
import { beforeAll, describe, expect, test, vi } from "vitest";
import { createClient } from "./create-client.js";
import { openapiOf } from "./test-client.mock.js";
import { HttpError } from "@toapi/common";

describe("Error Handling", () => {
  const cache = new PubSub();
  const handler = vi.fn(async () => {
    throw new Error("NEIN");
  });
  const serverLogger = {
    error: vi.fn(),
  };
  const api = defineApi({ cache, logger: serverLogger }).route("/throws", {
    GET: defineHandler({ authorize: () => true, response: z.never() }, handler),
    POST: defineHandler({ authorize: () => true, response: z.never() }, handler),
  });
  const requestHandler = createRequestHandler(api);
  const clientLogger = {
    error: vi.fn(),
  };
  let client: any;
  beforeAll(async () => {
    client = createClient(await openapiOf(api), "http://localhost", {
      fetch: (url, init) => requestHandler(new Request(url, init)),
      logger: clientLogger,
    });
  });

  test("Errors are cached for minTTL", async () => {
    const observable = client.throws.get();

    await expect(observable).rejects.toThrow();

    expect(client.throws.get()).toBe(observable);
  });

  test("Revalidated is no dangling promise", async () => {
    try {
      await client.throws.post();
    } catch (error) {
      expect(error).toBeInstanceOf(HttpError);
    }
  });
});
