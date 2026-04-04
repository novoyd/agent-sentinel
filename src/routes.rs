use axum::{extract::State, http::StatusCode, Json};
use chrono::Utc;

use crate::audit::log_event;
use crate::ows::{CliBridge, MockBridge, OwsBridge};
use crate::policy::{check_heartbeat_timeout, evaluate_action};
use crate::state::AppState;
use crate::types::*;

/// Create the appropriate OWS bridge (real CLI or mock fallback).
fn make_bridge() -> (Box<dyn OwsBridge>, BridgeMode) {
    match CliBridge::new() {
        Ok(cli) => {
            println!("[sentinel] Using real OWS CLI bridge");
            (Box::new(cli), BridgeMode::Cli)
        }
        Err(e) => {
            println!("[sentinel] OWS CLI not available ({}), using mock bridge", e);
            (Box::new(MockBridge), BridgeMode::Mock)
        }
    }
}

/// Freeze the agent and revoke its OWS API key if one exists.
fn freeze_agent(
    state: &mut SentinelState,
    reason: String,
    action: Option<AgentActionRequest>,
    policy_decision: Option<PolicyDecision>,
) {
    state.status = AgentStatus::Frozen;
    state.freeze_reason = Some(reason.clone());

    // Revoke the OWS API key on freeze
    if let Some(key_id) = &state.ows_key_id {
        let (bridge, bridge_mode) = make_bridge();
        state.bridge_mode = bridge_mode;
        match bridge.revoke_api_key(key_id) {
            Ok(()) => println!("[sentinel] OWS API key {} revoked", key_id),
            Err(e) => println!("[sentinel] Failed to revoke OWS key: {}", e),
        }
    }

    log_event(
        state,
        EventType::AgentFrozen,
        EventSeverity::Critical,
        &reason,
        action,
        policy_decision,
    );
}

// --- POST /api/setup ---

pub async fn setup(State(state): State<AppState>) -> Result<Json<SetupResponse>, StatusCode> {
    let mut s = state.write().await;

    let (bridge, bridge_mode) = make_bridge();

    // 1. Create wallets
    let agent_wallet = bridge
        .create_wallet("sentinel-agent", "solana")
        .map_err(|e| {
            eprintln!("[sentinel] Failed to create agent wallet: {}", e);
            StatusCode::INTERNAL_SERVER_ERROR
        })?;

    let recovery_wallet = bridge
        .create_wallet("sentinel-recovery", "solana")
        .map_err(|e| {
            eprintln!("[sentinel] Failed to create recovery wallet: {}", e);
            StatusCode::INTERNAL_SERVER_ERROR
        })?;

    // 2. Sign a setup proof
    let setup_signature = bridge
        .sign_message(&agent_wallet.name, &agent_wallet.chain, "agent-sentinel:init")
        .map_err(|e| {
            eprintln!("[sentinel] Failed to sign setup proof: {}", e);
            StatusCode::INTERNAL_SERVER_ERROR
        })?;

    // 3. Create OWS policy (chain restriction to Solana)
    let policy_id = "sentinel-policy";
    let policy_result = bridge.create_policy(
        policy_id,
        &["solana:5eykt4UsFv8P8NJdTREpY1vzqKqZKvdp"],
    );
    match &policy_result {
        Ok(output) => println!("[sentinel] OWS policy created: {}", output),
        Err(e) => println!("[sentinel] OWS policy creation failed (non-fatal): {}", e),
    }

    // 4. Create OWS API key scoped to agent wallet + policy
    let key_info = bridge.create_api_key(
        "sentinel-agent-key",
        &agent_wallet.name,
        policy_id,
    );
    let ows_key_id = match &key_info {
        Ok(info) => {
            println!("[sentinel] OWS API key created: {}", info.id);
            Some(info.id.clone())
        }
        Err(e) => {
            println!("[sentinel] OWS key creation failed (non-fatal): {}", e);
            None
        }
    };

    // 5. Initialize sentinel state
    s.status = AgentStatus::Active;
    s.agent_wallet = Some(agent_wallet.clone());
    s.recovery_wallet = Some(recovery_wallet.clone());
    s.policy = Policy::default();
    s.simulated_balance_usd = 100.0;
    s.total_spent_usd = 0.0;
    s.last_heartbeat = Some(Utc::now());
    s.freeze_reason = None;
    s.events.clear();
    s.bridge_mode = bridge_mode;
    s.ows_key_id = ows_key_id;
    s.ows_policy_id = if policy_result.is_ok() {
        Some(policy_id.to_string())
    } else {
        None
    };

    let setup_desc = format!(
        "Sentinel initialized. Agent: {}, Recovery: {}, proof: {}, OWS key: {}, OWS policy: {}",
        agent_wallet.address,
        recovery_wallet.address,
        &setup_signature[..16.min(setup_signature.len())],
        s.ows_key_id.as_deref().unwrap_or("none"),
        s.ows_policy_id.as_deref().unwrap_or("none"),
    );

    log_event(
        &mut s,
        EventType::SetupCompleted,
        EventSeverity::Info,
        &setup_desc,
        None,
        None,
    );

    Ok(Json(SetupResponse {
        status: s.status.clone(),
        agent_wallet,
        recovery_wallet,
        policy: s.policy.clone(),
        simulated_balance_usd: s.simulated_balance_usd,
    }))
}

// --- GET /api/status ---

pub async fn status(State(state): State<AppState>) -> Json<StatusResponse> {
    let mut s = state.write().await;

    // Heartbeat timeout check: if timed out and still active, freeze
    if let Some(reason) = check_heartbeat_timeout(&s) {
        if s.status == AgentStatus::Active {
            freeze_agent(&mut s, reason, None, None);
        }
    }

    let heartbeat_seconds_remaining = match (s.last_heartbeat, &s.status) {
        (Some(last_hb), AgentStatus::Active) => {
            let elapsed = Utc::now().signed_duration_since(last_hb).num_seconds();
            Some((s.policy.heartbeat_timeout_sec as i64 - elapsed).max(0))
        }
        _ => None,
    };

    Json(StatusResponse {
        status: s.status.clone(),
        bridge_mode: s.bridge_mode.clone(),
        agent_wallet: s.agent_wallet.clone(),
        recovery_wallet: s.recovery_wallet.clone(),
        policy: s.policy.clone(),
        simulated_balance_usd: s.simulated_balance_usd,
        total_spent_usd: s.total_spent_usd,
        last_heartbeat: s.last_heartbeat,
        heartbeat_seconds_remaining,
        lease_seconds_remaining: heartbeat_seconds_remaining,
        freeze_reason: s.freeze_reason.clone(),
        events: s.events.clone(),
        ows_key_id: s.ows_key_id.clone(),
        ows_policy_id: s.ows_policy_id.clone(),
    })
}

// --- POST /api/agent-action ---

pub async fn agent_action(
    State(state): State<AppState>,
    Json(request): Json<AgentActionRequest>,
) -> Json<ActionResponse> {
    let mut s = state.write().await;

    let result = evaluate_action(&s, &request);

    match result.decision {
        PolicyDecision::Allowed => {
            s.simulated_balance_usd -= request.amount_usd;
            s.total_spent_usd += request.amount_usd;

            // Sign a proof that this action was approved
            let (bridge, bridge_mode) = make_bridge();
            s.bridge_mode = bridge_mode;
            if let Some(wallet) = &s.agent_wallet {
                let proof_msg = format!("approved:{}:{}:{}", request.vendor, request.amount_usd, request.chain);
                match bridge.sign_message(&wallet.name, &wallet.chain, &proof_msg) {
                    Ok(sig) => println!("[sentinel] Action signed: {}...", &sig[..16.min(sig.len())]),
                    Err(e) => println!("[sentinel] Action signing failed (non-fatal): {}", e),
                }
            }

            log_event(
                &mut s,
                EventType::ActionAllowed,
                EventSeverity::Info,
                &result.reason,
                Some(request),
                Some(PolicyDecision::Allowed),
            );
        }
        PolicyDecision::Denied => {
            log_event(
                &mut s,
                EventType::ActionDenied,
                EventSeverity::Warning,
                &result.reason,
                Some(request),
                Some(PolicyDecision::Denied),
            );
        }
        PolicyDecision::Frozen => {
            freeze_agent(
                &mut s,
                result.reason.clone(),
                Some(request),
                Some(PolicyDecision::Frozen),
            );
        }
    }

    Json(ActionResponse {
        decision: result.decision,
        reason: result.reason,
        simulated_balance_usd: s.simulated_balance_usd,
        status: s.status.clone(),
    })
}

// --- POST /api/heartbeat ---

pub async fn heartbeat(State(state): State<AppState>) -> Json<HeartbeatResponse> {
    let mut s = state.write().await;

    if s.status != AgentStatus::Active {
        return Json(HeartbeatResponse {
            acknowledged: false,
            reason: Some("Agent is not active. Access lease cannot be renewed.".to_string()),
            next_deadline_sec: None,
            lease_ttl_sec: None,
        });
    }

    s.last_heartbeat = Some(Utc::now());

    log_event(
        &mut s,
        EventType::HeartbeatReceived,
        EventSeverity::Info,
        "Access lease renewed by agent heartbeat.",
        None,
        None,
    );

    Json(HeartbeatResponse {
        acknowledged: true,
        reason: None,
        next_deadline_sec: Some(s.policy.heartbeat_timeout_sec),
        lease_ttl_sec: Some(s.policy.heartbeat_timeout_sec),
    })
}

// --- POST /api/unfreeze ---

pub async fn unfreeze(State(state): State<AppState>) -> Json<UnfreezeResponse> {
    let mut s = state.write().await;

    if s.status != AgentStatus::Frozen {
        return Json(UnfreezeResponse {
            status: s.status.clone(),
            new_key_id: None,
            reason: "Agent is not frozen. Nothing to unfreeze.".to_string(),
        });
    }

    let (bridge, bridge_mode) = make_bridge();
    s.bridge_mode = bridge_mode;

    // Reissue a fresh OWS API key scoped to the same wallet + policy
    let new_key_id = match (&s.agent_wallet, &s.ows_policy_id) {
        (Some(wallet), Some(policy_id)) => {
            match bridge.create_api_key("sentinel-agent-key", &wallet.name, policy_id) {
                Ok(info) => {
                    println!("[sentinel] New OWS API key issued: {}", info.id);
                    Some(info.id)
                }
                Err(e) => {
                    println!("[sentinel] Key reissue failed: {}", e);
                    None
                }
            }
        }
        _ => None,
    };

    // Restore active state
    s.status = AgentStatus::Active;
    s.freeze_reason = None;
    s.last_heartbeat = Some(Utc::now()); // Reset the heartbeat clock
    s.ows_key_id = new_key_id.clone();

    if let Some(key_id) = &new_key_id {
        log_event(
            &mut s,
            EventType::KeyReissued,
            EventSeverity::Info,
            &format!("Fresh OWS API key issued: {}", key_id),
            None,
            None,
        );
    }

    let desc = format!(
        "Operator unfroze agent. New OWS key: {}",
        new_key_id.as_deref().unwrap_or("none"),
    );

    log_event(
        &mut s,
        EventType::AgentUnfrozen,
        EventSeverity::Info,
        &desc,
        None,
        None,
    );

    Json(UnfreezeResponse {
        status: s.status.clone(),
        new_key_id,
        reason: "Agent unfrozen. Fresh API key issued. Access lease reset.".to_string(),
    })
}

// --- POST /api/reset ---

pub async fn reset(State(state): State<AppState>) -> Json<ResetResponse> {
    let mut s = state.write().await;

    // Clean up OWS resources before resetting state
    let (bridge, _) = make_bridge();

    if let Some(key_id) = &s.ows_key_id {
        match bridge.revoke_api_key(key_id) {
            Ok(()) => println!("[sentinel] OWS key {} revoked on reset", key_id),
            Err(e) => println!("[sentinel] Key revoke on reset failed: {}", e),
        }
    }

    if let Some(policy_id) = &s.ows_policy_id {
        match bridge.delete_policy(policy_id) {
            Ok(()) => println!("[sentinel] OWS policy {} deleted on reset", policy_id),
            Err(e) => println!("[sentinel] Policy delete on reset failed: {}", e),
        }
    }

    if let Some(wallet) = &s.agent_wallet {
        match bridge.delete_wallet(&wallet.name) {
            Ok(()) => println!("[sentinel] Agent wallet deleted on reset"),
            Err(e) => println!("[sentinel] Agent wallet delete failed: {}", e),
        }
    }

    if let Some(wallet) = &s.recovery_wallet {
        match bridge.delete_wallet(&wallet.name) {
            Ok(()) => println!("[sentinel] Recovery wallet deleted on reset"),
            Err(e) => println!("[sentinel] Recovery wallet delete failed: {}", e),
        }
    }

    // Reset state
    *s = SentinelState::default();

    log_event(
        &mut s,
        EventType::ResetCompleted,
        EventSeverity::Info,
        "Sentinel state reset. OWS resources cleaned up.",
        None,
        None,
    );

    Json(ResetResponse {
        reset: true,
        status: s.status.clone(),
        events: s.events.clone(),
    })
}
