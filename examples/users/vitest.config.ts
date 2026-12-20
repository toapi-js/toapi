import { defineConfig } from "vitest/config";

// without the Toapi plugin from vite.config.ts: the tests start the servers
export default defineConfig({
  test: { testTimeout: 30_000, hookTimeout: 30_000 },
});
