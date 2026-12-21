# users

The API of [`rust/examples/users-server`](../../rust/examples/users-server) in
TypeScript, and the end-to-end tests that check that Toapi clients and servers
in TypeScript and Rust work with each other.

```
src/api.ts (defineApi)
   │  @toapi/vite-plugin, on every reload of the dev server
   ▼
openapi.json + openapi.d.json.ts  (committed; a test fails when they are out of date)
   │  import openapi from "../openapi.json"
   ▼
src/client.ts  createClient(openapi, url) → api.users.id(1).get()
```

- `pnpm dev` serves the API at `http://localhost:5173/api` and rewrites
  `openapi.json` and `openapi.d.json.ts` when `src/api.ts` changes.
- `pnpm start` serves the API without Vite (`PORT=0` picks a free port).
- `pnpm typecheck` also runs the compile-time checks in `tests/types.ts`.

## End-to-end tests

| Client | Server | Where |
|---|---|---|
| TypeScript, built from either server's `openapi.json` | TypeScript | `tests/e2e.test.ts` |
| TypeScript, built from either server's `openapi.json` | Rust | `tests/e2e.test.ts` |
| Rust, generated from either server's `openapi.json` | Rust | `rust/examples/users-client/tests/e2e.rs` |
| Rust, generated from either server's `openapi.json` | TypeScript | `rust/examples/users-client/tests/e2e.rs` |

Each test starts its own server with an empty database. To run all of them,
from the repository root:

```sh
pnpm install && pnpm build
cargo build --manifest-path rust/Cargo.toml -p users-server
TOAPI_E2E_RUST_SERVER=$PWD/rust/target/debug/users-server pnpm --filter @toapi/example-users test
cargo test --manifest-path rust/Cargo.toml -p users-client --test e2e -- --include-ignored
```

Without `TOAPI_E2E_RUST_SERVER`, the TypeScript tests against the Rust server
are skipped; without `--include-ignored`, the Rust tests against the
TypeScript server are.
