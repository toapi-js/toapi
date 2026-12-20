import { generateOpenAPISchema } from "@toapi/server";
import { api } from "./api.mock.js";
import type { OpenAPIDocument } from "./openapi-client-types.js";

/** The OpenAPI document of the mock API, which the test clients are built from. */
export const openapi = (await generateOpenAPISchema(api)) as OpenAPIDocument;

/** The OpenAPI document of another API, for a client built from it. */
export async function openapiOf(
  api: Parameters<typeof generateOpenAPISchema>[0],
) {
  return (await generateOpenAPISchema(api)) as OpenAPIDocument;
}
