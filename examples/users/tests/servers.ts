import { type ChildProcess, spawn } from "node:child_process";
import { createInterface } from "node:readline";
import path from "node:path";

const root = path.resolve(import.meta.dirname, "..");

/**
 * The servers the clients are tested against. Both print
 * `listening on <url>` once they accept requests.
 *
 * The Rust server is the binary of `rust/examples/users-server`; its tests
 * run when `TOAPI_E2E_RUST_SERVER` points at it:
 *
 * ```sh
 * cargo build --manifest-path rust/Cargo.toml -p users-server
 * TOAPI_E2E_RUST_SERVER=$PWD/rust/target/debug/users-server pnpm --filter @toapi/example-users test
 * ```
 */
export const servers = {
  js: {
    command: process.execPath,
    args: ["src/server.ts"],
  },
  rust: process.env.TOAPI_E2E_RUST_SERVER
    ? { command: process.env.TOAPI_E2E_RUST_SERVER, args: [] }
    : undefined,
} satisfies Record<string, { command: string; args: string[] } | undefined>;

export type ServerName = keyof typeof servers;

export interface RunningServer {
  url: string;
  stop(): void;
}

/** Starts a fresh server with an empty database on a free port. */
export async function startServer(name: ServerName): Promise<RunningServer> {
  const server = servers[name];
  if (!server) throw new Error(`the ${name} server is not configured`);
  const child: ChildProcess = spawn(server.command, server.args, {
    cwd: root,
    env: {
      ...process.env,
      PORT: "0",
      NODE_NO_WARNINGS: "1",
      TOAPI_THROTTLE_MS: "50",
    },
    stdio: ["ignore", "pipe", "inherit"],
  });
  const lines = createInterface({ input: child.stdout! });
  const url = await new Promise<string>((resolve, reject) => {
    const timeout = setTimeout(
      () => reject(new Error(`the ${name} server didn't start in time`)),
      30_000,
    );
    child.once("exit", (code) =>
      reject(new Error(`the ${name} server exited with ${code}`)),
    );
    lines.once("line", (line) => {
      clearTimeout(timeout);
      const url = line.match(/^listening on (.+)$/)?.[1];
      if (url) resolve(url);
      else
        reject(new Error(`unexpected output from the ${name} server: ${line}`));
    });
  });
  return { url, stop: () => child.kill() };
}
