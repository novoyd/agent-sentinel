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
        .route("/api/agent-action", post(routes::agent_action))
        .route("/api/reset", post(routes::reset));

    let app = api_routes
        .fallback_service(ServeDir::new("static"))
        .with_state(app_state);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:3000")
        .await
        .expect("Failed to bind to port 3000");

    println!("Agent Sentinel running at http://127.0.0.1:3000");

    axum::serve(listener, app).await.expect("Server failed");
}
