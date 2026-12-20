/**
 * A minimal OpenAPI document for an API defined in a test: the paths and
 * methods, which is all `createClient` needs at runtime.
 */
export function openapiOf(api: { routes: Record<string, unknown> }) {
  return {
    openapi: "3.1.0",
    paths: Object.fromEntries(
      Object.entries(api.routes).map(([path, route]) => [
        path.replace(/:(\w+)/g, "{$1}"),
        Object.fromEntries(
          Object.keys(route as object).map((method) => [
            method.toLowerCase(),
            {},
          ]),
        ),
      ]),
    ),
  };
}
