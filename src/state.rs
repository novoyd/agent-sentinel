use std::sync::Arc;
use tokio::sync::RwLock;

use crate::types::SentinelState;

/// Shared application state, wrapped for safe concurrent access across Axum handlers.
pub type AppState = Arc<RwLock<SentinelState>>;

pub fn new_app_state() -> AppState {
    Arc::new(RwLock::new(SentinelState::default()))
}
