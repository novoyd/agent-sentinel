use std::sync::Arc;
use tokio::sync::RwLock;

use crate::storage;
use crate::types::SentinelState;

/// Shared application state, wrapped for safe concurrent access across Axum handlers.
pub type AppState = Arc<RwLock<SentinelState>>;

pub fn new_app_state() -> AppState {
    let initial_state = match storage::load_state() {
        Ok(Some(state)) => {
            println!("[sentinel] Recovered persisted state from disk");
            state
        }
        Ok(None) => SentinelState::default(),
        Err(error) => {
            eprintln!("[sentinel] Failed to recover persisted state: {}", error);
            SentinelState::default()
        }
    };

    Arc::new(RwLock::new(initial_state))
}
