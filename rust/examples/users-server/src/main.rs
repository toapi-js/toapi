//! Serves the example API: `PORT=3000 cargo run -p users-server`. `PORT=0`
//! picks a free port. The first line printed is `listening on <url>`, which
//! the end-to-end tests of the TypeScript client read.

use std::{io::Write, time::Duration};

use users_server::{AppState, api};

#[tokio::main]
async fn main() {
    let mut api = api();
    if let Some(ms) = std::env::var("TOAPI_THROTTLE_MS")
        .ok()
        .and_then(|ms| ms.parse().ok())
    {
        api = api.throttle(Duration::from_millis(ms));
    }
    let router = axum::Router::new()
        .nest("/api", api.into_router())
        .with_state(AppState::default());
    let port = std::env::var("PORT").unwrap_or_else(|_| "3000".into());
    let listener = tokio::net::TcpListener::bind(format!("127.0.0.1:{port}"))
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap();
    println!("listening on http://{addr}/api");
    std::io::stdout().flush().unwrap();
    axum::serve(listener, router).await.unwrap();
}
