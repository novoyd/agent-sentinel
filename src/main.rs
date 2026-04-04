mod audit;
mod ows;
mod policy;
mod routes;
mod state;
mod types;

use axum::{routing::{get, post}, Router};
use tower_http::services::ServeDir;

#[tokio::main]
async fn main() {
    let app_state = state::new_app_state();

    let api_routes = Router::new()
        .route("/api/setup", post(routes::setup))
        .route("/api/status", get(routes::status))
        .route("/api/heartbeat", post(routes::heartbeat))
        .route("/api/renew-lease", post(routes::heartbeat))
        .route("/api/agent-action", post(routes::agent_action))
        .route("/api/unfreeze", post(routes::unfreeze))
        .route("/api/reset", post(routes::reset));

    let app = api_routes
        .fallback_service(ServeDir::new("static"))
        .with_state(app_state);

    let port = std::env::var("PORT")
        .ok()
        .and_then(|value| value.parse::<u16>().ok())
        .unwrap_or(3000);
    let bind_addr = format!("127.0.0.1:{port}");

    let listener = tokio::net::TcpListener::bind(&bind_addr)
        .await
        .unwrap_or_else(|_| panic!("Failed to bind to {}", bind_addr));

    println!("Agent Sentinel running at http://{}", bind_addr);

    axum::serve(listener, app).await.expect("Server failed");
}
