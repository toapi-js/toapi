import { createClient } from "@toapi/client";
// written by @toapi/vite-plugin whenever the dev server reloads the API
import openapi from "../openapi.json";

export const client = createClient(openapi, "/api");
