import toapi from "@toapi/vite-plugin";
import { defineConfig } from "vite";

// `vite` serves the API at /api and rewrites openapi.json (and its types,
// openapi.d.json.ts) whenever src/api.ts changes.
export default defineConfig({
  plugins: [toapi({ basePath: "/api" })],
});
