use std::time::Duration;

use futures::StreamExt;
use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderValue};
use toapi_client::{Client, Error};
use users_client::*;

/// The server a test runs against: the Rust example server in this process,
/// or the TypeScript one (`examples/users`) in a Node process.
#[derive(Clone, Copy)]
enum Server {
    Rust,
    Js,
}

/// A running server; the Node process is killed when it's dropped.
struct Running {
    url: String,
    _process: Option<tokio::process::Child>,
}

impl std::ops::Deref for Running {
    type Target = str;

    fn deref(&self) -> &str {
        &self.url
    }
}

async fn start_server(server: Server) -> Running {
    match server {
        Server::Rust => {
            let router = axum::Router::new()
                .nest(
                    "/api",
                    users_server::api()
                        .throttle(Duration::from_millis(50))
                        .into_router(),
                )
                .with_state(users_server::AppState::default());
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
            Running {
                url: format!("http://{addr}/api"),
                _process: None,
            }
        }
        Server::Js => start_js_server().await,
    }
}

/// Starts `node src/server.ts` in `examples/users` on a free port. Needs Node
/// and the built `@toapi/*` packages (`pnpm install && pnpm build`).
async fn start_js_server() -> Running {
    use tokio::io::{AsyncBufReadExt, BufReader};

    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../examples/users");
    let mut child = tokio::process::Command::new("node")
        .arg("src/server.ts")
        .current_dir(dir)
        .env("PORT", "0")
        .env("NODE_NO_WARNINGS", "1")
        .stdout(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("could not start node");
    let stdout = child.stdout.take().unwrap();
    let mut lines = BufReader::new(stdout).lines();
    let line = tokio::time::timeout(Duration::from_secs(30), lines.next_line())
        .await
        .expect("the TypeScript server didn't start in time")
        .unwrap()
        .expect("the TypeScript server exited");
    let url = line
        .strip_prefix("listening on ")
        .unwrap_or_else(|| panic!("unexpected output from the TypeScript server: {line}"))
        .to_string();
    // keep reading so the server never blocks on a full pipe
    tokio::spawn(async move { while let Ok(Some(_)) = lines.next_line().await {} });
    Running {
        url,
        _process: Some(child),
    }
}

fn http_client(user: &str) -> reqwest::Client {
    let mut headers = HeaderMap::new();
    headers.insert(
        AUTHORIZATION,
        HeaderValue::from_str(&format!("Bearer {user}")).unwrap(),
    );
    reqwest::Client::builder()
        .cookie_store(true)
        .default_headers(headers)
        .build()
        .unwrap()
}

fn api(base_url: &str, user: &str) -> Api {
    Api::from_client(
        Client::builder(base_url)
            .http_client(http_client(user))
            .build(),
    )
}

async fn next<T>(stream: &mut (impl futures::Stream<Item = T> + Unpin)) -> T {
    tokio::time::timeout(Duration::from_secs(5), stream.next())
        .await
        .expect("timed out waiting for the stream")
        .expect("stream ended")
}

async fn queries_and_mutations(server: Server) {
    let base_url = start_server(server).await;
    let api = api(&base_url, "alice");

    let alice = api
        .users
        .post()
        .name("Alice")
        .role(Role::Admin)
        .await
        .unwrap();
    assert_eq!(alice.name, "Alice");
    let id = alice.id;

    let fetched = api.users.id(id).get().await.unwrap();
    assert_eq!(*fetched, alice);

    let renamed = api
        .users
        .id(id)
        .put()
        .name("Alicia")
        .role(Role::Member)
        .await
        .unwrap();
    assert_eq!(renamed.name, "Alicia");

    // the PUT invalidated `user:{id}`, so this isn't served from the cache
    let fetched = api.users.id(id).get().await.unwrap();
    assert_eq!(fetched.name, "Alicia");

    let users = api.users.get().limit(10).await.unwrap();
    assert_eq!(*users, vec![renamed]);

    api.users.id(id).delete().await.unwrap();
    let err = api.users.id(id).get().await.unwrap_err();
    assert!(
        matches!(err, Error::Status { status, .. } if status == 404),
        "{err}"
    );
}

#[tokio::test]
async fn calls_build_request_structs() {
    let api = Api::from_client(
        Client::builder("http://localhost")
            .invalidation_stream(false)
            .build(),
    );

    assert_eq!(
        api.users.id(7).get().into_request(),
        GetUsersByIdRequest { id: 7 }
    );
    assert_eq!(
        api.users.get().into_request(),
        GetUsersRequest {
            query: GetUsersQuery { limit: None }
        }
    );
    assert_eq!(
        api.users
            .id(7)
            .put()
            .role(Role::Admin)
            .name("Ada")
            .into_request(),
        PutUsersByIdRequest {
            id: 7,
            body: NewUser {
                name: "Ada".into(),
                role: Role::Admin
            }
        }
    );
}

async fn whole_query_and_body(server: Server) {
    let base_url = start_server(server).await;
    let api = api(&base_url, "alice");

    let new_user = NewUser {
        name: "Dora".into(),
        role: Role::Member,
    };
    let dora = api.users.post().body(new_user.clone()).await.unwrap();
    assert_eq!(dora.name, "Dora");

    let users = api
        .users
        .get()
        .query(GetUsersQuery { limit: Some(1) })
        .await
        .unwrap();
    assert_eq!(*users, vec![dora.clone()]);

    // setters still work after a whole struct, and the last one wins
    assert_eq!(
        api.users
            .get()
            .query(GetUsersQuery { limit: Some(1) })
            .limit(5)
            .into_request(),
        GetUsersRequest {
            query: GetUsersQuery { limit: Some(5) }
        }
    );
    assert_eq!(
        api.users
            .id(dora.id)
            .put()
            .body(new_user.clone())
            .into_request(),
        PutUsersByIdRequest {
            id: dora.id,
            body: new_user
        }
    );
}

async fn request_structs_run_on_the_client(server: Server) {
    let base_url = start_server(server).await;
    let api = api(&base_url, "alice");

    let request = PostUsersRequest {
        body: NewUser {
            name: "Bob".into(),
            role: Role::Member,
        },
    };
    let bob = api.client().call(request).await.unwrap();
    let fetched = api
        .client()
        .call(GetUsersByIdRequest { id: bob.id })
        .await
        .unwrap();
    assert_eq!(*fetched, bob);
}

async fn unauthorized_mutation(server: Server) {
    let base_url = start_server(server).await;
    let api = Api::new(&*base_url);
    let err = api
        .users
        .post()
        .name("Mallory")
        .role(Role::Admin)
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::Status { status, .. } if status == 401),
        "{err}"
    );
}

async fn watch_follows_own_mutations(server: Server) {
    let base_url = start_server(server).await;
    let api = api(&base_url, "alice");

    let mut users = Box::pin(api.users.get().watch());
    assert_eq!(*next(&mut users).await.unwrap(), vec![]);

    let bob = api
        .users
        .post()
        .name("Bob")
        .role(Role::Member)
        .await
        .unwrap();
    // the mutation resolves after the watched query was refetched
    assert_eq!(*next(&mut users).await.unwrap(), vec![bob]);
}

async fn watch_follows_other_clients_through_the_invalidation_stream(server: Server) {
    let base_url = start_server(server).await;
    let alice = api(&base_url, "alice");
    let bob = api(&base_url, "bob");

    let carol = alice
        .users
        .post()
        .name("Carol")
        .role(Role::Member)
        .await
        .unwrap();
    let id = carol.id;

    let mut watched = Box::pin(bob.users.id(id).get().watch());
    assert_eq!(next(&mut watched).await.unwrap().name, "Carol");
    // give bob's invalidation stream time to connect
    tokio::time::sleep(Duration::from_millis(200)).await;

    alice
        .users
        .id(id)
        .put()
        .name("Caroline")
        .role(Role::Admin)
        .await
        .unwrap();
    let mut user = next(&mut watched).await.unwrap();
    // bob may refetch once more on (re)connect; wait for the update
    while user.name != "Caroline" {
        user = next(&mut watched).await.unwrap();
    }
    assert_eq!(user.name, "Caroline");
}

async fn collect<T>(stream: toapi_client::ResponseStream<T>) -> Vec<T> {
    tokio::time::timeout(Duration::from_secs(5), stream.map(Result::unwrap).collect())
        .await
        .expect("timed out waiting for the stream to end")
}

async fn streamed_responses(server: Server) {
    let base_url = start_server(server).await;
    let api = api(&base_url, "alice");

    let mut created = Vec::new();
    for name in ["Ada", "Grace", "Linus"] {
        created.push(
            api.users
                .post()
                .name(name)
                .role(Role::Member)
                .await
                .unwrap(),
        );
    }

    let users = collect(api.users.stream.get().await.unwrap()).await;
    assert_eq!(users, created);
    let limited = collect(api.users.stream.get().limit(2).await.unwrap()).await;
    assert_eq!(limited, created[..2]);

    // the second request is served from the server's cache, still as NDJSON
    let cached = collect(api.users.stream.get().await.unwrap()).await;
    assert_eq!(cached, created);

    // the stream's `users` tag is invalidated by the next POST
    let margaret = api
        .users
        .post()
        .name("Margaret")
        .role(Role::Admin)
        .await
        .unwrap();
    created.push(margaret);
    let users = collect(
        api.client()
            .call(GetUsersStreamRequest {
                query: GetUsersStreamQuery { limit: None },
            })
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(users, created);
}

/// The client generated from the OpenAPI document of the TypeScript server
/// (`examples/users/openapi.json`), to check that the Rust generator reads
/// the documents `@toapi/server` writes.
mod from_js {
    toapi_client::generate!("../../../examples/users/openapi.json");
}

async fn client_from_the_js_document(server: Server) {
    use from_js::{Api, Role};

    let base_url = start_server(server).await;
    let api = Api::from_client(
        Client::builder(&*base_url)
            .http_client(http_client("alice"))
            .build(),
    );

    let ada = api
        .users
        .post()
        .name("Ada")
        .role(Role::Admin)
        .await
        .unwrap();
    let fetched = api.users.id(ada.id).get().await.unwrap();
    assert_eq!(*fetched, ada);

    let users = api.users.get().limit(10).await.unwrap();
    assert_eq!(*users, vec![ada.clone()]);

    let renamed = api
        .users
        .id(ada.id)
        .put()
        .body(from_js::NewUser {
            name: "Ada L.".into(),
            role: Role::Member,
        })
        .await
        .unwrap();
    assert_eq!(api.users.id(ada.id).get().await.unwrap().name, renamed.name);

    let streamed = collect(api.users.stream.get().await.unwrap()).await;
    assert_eq!(streamed, vec![renamed]);

    api.users.id(ada.id).delete().await.unwrap();
    let err = api.users.id(ada.id).get().await.unwrap_err();
    assert!(
        matches!(err, Error::Status { status, .. } if status == 404),
        "{err}"
    );
}

/// Every test above, against both servers. The TypeScript server needs Node
/// and the built packages, so those tests are ignored by default; run them
/// with `cargo test -p users-client --test e2e -- --include-ignored` after
/// `pnpm install && pnpm build` in the repository root.
macro_rules! against_both_servers {
    ($($test:ident),* $(,)?) => {
        mod rust_server {
            $(
                #[tokio::test]
                async fn $test() {
                    super::$test(super::Server::Rust).await
                }
            )*
        }

        mod js_server {
            $(
                #[tokio::test]
                #[ignore = "needs Node and the built @toapi packages"]
                async fn $test() {
                    super::$test(super::Server::Js).await
                }
            )*
        }
    };
}

against_both_servers!(
    queries_and_mutations,
    whole_query_and_body,
    request_structs_run_on_the_client,
    unauthorized_mutation,
    watch_follows_own_mutations,
    watch_follows_other_clients_through_the_invalidation_stream,
    streamed_responses,
    client_from_the_js_document,
);
