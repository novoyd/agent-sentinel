pub mod audit;
pub mod ows;
pub mod policy;
pub mod routes;
pub mod state;
pub mod storage;
pub mod types;

use axum::{
    routing::{get, post},
    Router,
};
use tower_http::services::ServeDir;

use crate::state::AppState;

pub fn build_app(app_state: AppState) -> Router {
    let api_routes = Router::new()
        .route("/api/setup", post(routes::setup))
        .route("/api/status", get(routes::status))
        .route("/api/presets/solana-x402", get(routes::solana_x402_preset))
        .route("/api/presets/base-x402-demo", get(routes::base_x402_demo_preset))
        .route("/api/service-schema", get(routes::service_schema))
        .route("/api/heartbeat", post(routes::heartbeat))
        .route("/api/renew-lease", post(routes::heartbeat))
        .route("/api/agent-action", post(routes::agent_action))
        .route("/api/policy", post(routes::update_policy))
        .route("/api/recover", post(routes::recover))
        .route("/api/unfreeze", post(routes::unfreeze))
        .route("/api/reset", post(routes::reset));

    api_routes
        .fallback_service(ServeDir::new("static"))
        .with_state(app_state)
}
