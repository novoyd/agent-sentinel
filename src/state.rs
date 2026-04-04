use std::sync::Arc;
use tokio::sync::RwLock;

use crate::storage;
use crate::types::{strip_legacy_starter_policy, SentinelState};

/// Shared application state, wrapped for safe concurrent access across Axum handlers.
pub type AppState = Arc<RwLock<SentinelState>>;

pub fn new_app_state() -> AppState {
    let initial_state = match storage::load_state() {
        Ok(Some(state)) => {
            println!("[sentinel] Recovered persisted state from disk");
            let mut state = state;
            let mut migrated_wallet_addresses = false;
            if let Some(wallet) = state.agent_wallet.as_mut() {
                let original_len = wallet.addresses_by_chain.len();
                wallet.ensure_primary_address_entry();
                migrated_wallet_addresses |= wallet.addresses_by_chain.len() != original_len;
            }
            if let Some(wallet) = state.recovery_wallet.as_mut() {
                let original_len = wallet.addresses_by_chain.len();
                wallet.ensure_primary_address_entry();
                migrated_wallet_addresses |= wallet.addresses_by_chain.len() != original_len;
            }
            if strip_legacy_starter_policy(&mut state.policy) {
                println!("[sentinel] Removed legacy starter vendors from persisted policy");
                if let Err(error) = storage::save_state(&state) {
                    eprintln!("[sentinel] Failed to persist migrated state: {}", error);
                }
            }
            if migrated_wallet_addresses {
                println!("[sentinel] Added primary-chain addresses to persisted wallet metadata");
                if let Err(error) = storage::save_state(&state) {
                    eprintln!("[sentinel] Failed to persist migrated wallet addresses: {}", error);
                }
            }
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
