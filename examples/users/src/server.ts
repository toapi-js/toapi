/**
 * Serves the API on its own, like `rust/examples/users-server`:
 * `PORT=3000 node src/server.ts`. `PORT=0` picks a free port. The first line
 * printed is `listening on <url>`.
 */
import { createRequestHandler, HttpError } from "@toapi/server";
import { serve } from "srvx";
import { api } from "./api.ts";

// expected errors (401, 404) are responses, not something to log
api.logger = {
  error: (error) => {
    if (!(error instanceof HttpError)) console.error(error);
  },
};

const handler = createRequestHandler(api, { basePath: "/api" });

const server = serve({
  port: Number(process.env.PORT ?? 3000),
  hostname: "127.0.0.1",
  fetch: handler,
  silent: true,
});
await server.ready();
const url = new URL(server.url!);
console.log(`listening on http://127.0.0.1:${url.port}/api`);
