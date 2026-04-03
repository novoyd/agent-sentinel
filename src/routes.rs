use axum::{extract::State, http::StatusCode, Json};
use chrono::Utc;

use crate::audit::log_event;
use crate::ows::{MockBridge, OwsBridge};
use crate::policy::{check_heartbeat_timeout, evaluate_action};
use crate::state::AppState;
use crate::types::*;

fn freeze_agent(
    state: &mut SentinelState,
    reason: String,
    action: Option<AgentActionRequest>,
    policy_decision: Option<PolicyDecision>,
) {
    state.status = AgentStatus::Frozen;
    state.freeze_reason = Some(reason.clone());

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

    let bridge = MockBridge;

    let agent_wallet = bridge
        .create_wallet("sentinel-agent", "solana")
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let recovery_wallet = bridge
        .create_wallet("sentinel-recovery", "solana")
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let setup_signature = bridge
        .sign_message(&agent_wallet.name, &agent_wallet.chain, "agent-sentinel:init")
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    s.status = AgentStatus::Active;
    s.agent_wallet = Some(agent_wallet.clone());
    s.recovery_wallet = Some(recovery_wallet.clone());
    s.policy = Policy::default();
    s.simulated_balance_usd = 100.0;
    s.total_spent_usd = 0.0;
    s.last_heartbeat = Some(Utc::now());
    s.freeze_reason = None;
    s.events.clear();

    log_event(
        &mut s,
        EventType::SetupCompleted,
        EventSeverity::Info,
        &format!(
            "Sentinel initialized. Agent wallet: {}, Recovery wallet: {}, setup proof: {}",
            agent_wallet.address, recovery_wallet.address, setup_signature
        ),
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

    // Calculate heartbeat seconds remaining
    let heartbeat_seconds_remaining = match (s.last_heartbeat, &s.status) {
        (Some(last_hb), AgentStatus::Active) => {
            let elapsed = Utc::now().signed_duration_since(last_hb).num_seconds();
            Some((s.policy.heartbeat_timeout_sec as i64 - elapsed).max(0))
        }
        _ => None,
    };

    Json(StatusResponse {
        status: s.status.clone(),
        agent_wallet: s.agent_wallet.clone(),
        recovery_wallet: s.recovery_wallet.clone(),
        policy: s.policy.clone(),
        simulated_balance_usd: s.simulated_balance_usd,
        total_spent_usd: s.total_spent_usd,
        last_heartbeat: s.last_heartbeat,
        heartbeat_seconds_remaining,
        freeze_reason: s.freeze_reason.clone(),
        events: s.events.clone(),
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
            reason: Some("Agent is not active. Cannot accept heartbeat.".to_string()),
            next_deadline_sec: None,
        });
    }

    s.last_heartbeat = Some(Utc::now());

    log_event(
        &mut s,
        EventType::HeartbeatReceived,
        EventSeverity::Info,
        "Heartbeat received.",
        None,
        None,
    );

    Json(HeartbeatResponse {
        acknowledged: true,
        reason: None,
        next_deadline_sec: Some(s.policy.heartbeat_timeout_sec),
    })
}

// --- POST /api/reset ---

pub async fn reset(State(state): State<AppState>) -> Json<ResetResponse> {
    let mut s = state.write().await;
    *s = SentinelState::default();

    log_event(
        &mut s,
        EventType::ResetCompleted,
        EventSeverity::Info,
        "Sentinel state reset.",
        None,
        None,
    );

    Json(ResetResponse {
        reset: true,
        status: s.status.clone(),
        events: s.events.clone(),
    })
}
