import {
  buildUrl,
  createRuntime,
  type Options,
  type ProxyMethods,
} from "./create-fetch-client.js";
import type { OpenAPIClient, OpenAPIDocument } from "./openapi-client-types.js";

const HTTP_METHODS = ["get", "post", "put", "patch", "delete"] as const;
/** Properties every node with a GET has besides the HTTP methods. */
const NODE_METHODS = ["revalidate"];

interface TreeNode {
  statics: Map<string, TreeNode>;
  param?: { name: string; node: TreeNode };
  methods: Set<string>;
}

function emptyNode(): TreeNode {
  return { statics: new Map(), methods: new Set() };
}

/**
 * Builds the path tree of an OpenAPI document.
 *
 * Fails, like the Rust client generator, when two paths use different
 * parameter names at the same position or a segment would clash with a
 * method.
 */
export function buildTree(document: OpenAPIDocument): TreeNode {
  const root = emptyNode();
  for (const [path, item] of Object.entries(document.paths ?? {})) {
    let node = root;
    let prefix = "";
    for (const segment of path.split("/").filter(Boolean)) {
      const param = segment.match(/^\{(.+)\}$/)?.[1];
      if (param) {
        if (!node.param) {
          node.param = { name: param, node: emptyNode() };
        } else if (node.param.name !== param) {
          throw new Error(
            `Toapi: \`${prefix}/{${node.param.name}}\` and \`${prefix}/{${param}}\` use different parameter names at the same position`,
          );
        }
        node = node.param.node;
      } else {
        let child = node.statics.get(segment);
        if (!child) {
          child = emptyNode();
          node.statics.set(segment, child);
        }
        node = child;
      }
      prefix += `/${segment}`;
    }
    for (const method of HTTP_METHODS) {
      if (item && typeof item === "object" && method in item) {
        node.methods.add(method);
      }
    }
  }
  check(root, "");
  return root;
}

function check(node: TreeNode, path: string) {
  const reserved = [...HTTP_METHODS, ...NODE_METHODS];
  const names = [...node.statics.keys()];
  if (node.param) names.push(node.param.name);
  for (const name of names) {
    if (reserved.includes(name)) {
      throw new Error(
        `Toapi: the segment \`${name}\` after \`${path || "/"}\` would clash with the \`${name}\` method`,
      );
    }
  }
  if (node.param && node.statics.has(node.param.name)) {
    throw new Error(
      `Toapi: \`${path}/${node.param.name}\` and \`${path}/{${node.param.name}}\` both map to \`${node.param.name}\``,
    );
  }
  for (const [segment, child] of node.statics) {
    check(child, `${path}/${segment}`);
  }
  if (node.param) check(node.param.node, `${path}/{${node.param.name}}`);
}

/**
 * Creates a client for the API an OpenAPI document describes:
 *
 * ```ts
 * import openapi from "./openapi.json";
 *
 * const api = createClient(openapi, "https://example.com/api");
 * const user = await api.users.id(1).get();
 * ```
 *
 * The types come from the `openapi.d.json.ts` next to `openapi.json`, which
 * `@toapi/vite-plugin` writes along with it, or `toapi-client types
 * openapi.json` generates for any document (e.g. one from a Rust server).
 */
export function createClient<Routes>(
  document: OpenAPIDocument<Routes>,
  apiUrl: string,
  options: Options = {},
): OpenAPIClient<Routes> {
  const tree = buildTree(document);
  const runtime = createRuntime(apiUrl, options);
  return createNode(
    runtime,
    tree,
    apiUrl.replace(/\/$/, ""),
    true,
  ) as OpenAPIClient<Routes>;
}

function createNode(
  runtime: ProxyMethods,
  node: TreeNode,
  url: string,
  isRoot = false,
) {
  const target: Record<string, unknown> = {};

  for (const [segment, child] of node.statics) {
    let value: unknown;
    Object.defineProperty(target, segment, {
      enumerable: true,
      get: () => {
        value ??= createNode(runtime, child, `${url}/${segment}`);
        return value;
      },
    });
  }

  if (node.param) {
    const { name, node: child } = node.param;
    target[name] = (value: string | number | boolean) =>
      createNode(runtime, child, `${url}/${encodeURIComponent(String(value))}`);
  }

  // the operations of the root path `/`
  const self = isRoot ? `${url}/` : url;
  for (const method of node.methods) {
    switch (method) {
      case "get":
        target.get = (query?: unknown, init?: RequestInit) =>
          runtime.load(buildUrl(self, query), init);
        target.revalidate = (query?: unknown) =>
          runtime.revalidate(buildUrl(self, query));
        break;
      case "delete":
        target.delete = (query?: unknown, init?: RequestInit) =>
          runtime.mutate("DELETE", buildUrl(self, query), undefined, init);
        break;
      default:
        target[method] = (
          body?: unknown,
          init?: RequestInit & { query?: unknown },
        ) => {
          const { query, ...rest } = init ?? {};
          return runtime.mutate(
            method.toUpperCase(),
            buildUrl(self, query),
            body,
            rest,
          );
        };
    }
  }

  return target;
}
