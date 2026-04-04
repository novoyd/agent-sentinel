use crate::types::{AgentActionRequest, AgentStatus, PolicyDecision, PolicyResult, SentinelState};

/// Evaluate an agent action request against the current policy and state.
/// Returns a PolicyResult with the decision and reason.
pub fn evaluate_action(state: &SentinelState, request: &AgentActionRequest) -> PolicyResult {
    if !request.amount_usd.is_finite() || request.amount_usd <= 0.0 {
        return PolicyResult {
            decision: PolicyDecision::Denied,
            reason: "Amount must be a positive finite number.".to_string(),
        };
    }

    if request.vendor.trim().is_empty() {
        return PolicyResult {
            decision: PolicyDecision::Denied,
            reason: "Vendor is required.".to_string(),
        };
    }

    if request.chain.trim().is_empty() {
        return PolicyResult {
            decision: PolicyDecision::Denied,
            reason: "Chain is required.".to_string(),
        };
    }

    // Check 1: Is the agent frozen?
    if state.status == AgentStatus::Frozen {
        return PolicyResult {
            decision: PolicyDecision::Denied,
            reason: "Agent is frozen. All actions denied.".to_string(),
        };
    }

    // Check 2: Is the agent even initialized?
    if state.status == AgentStatus::Uninitialized {
        return PolicyResult {
            decision: PolicyDecision::Denied,
            reason: "Agent not initialized. Run setup first.".to_string(),
        };
    }

    // Check 3: Spend cap per transaction
    if request.amount_usd > state.policy.max_spend_per_tx {
        return PolicyResult {
            decision: PolicyDecision::Frozen,
            reason: format!(
                "Transaction amount ${:.2} exceeds max ${:.2} per tx. Agent frozen.",
                request.amount_usd, state.policy.max_spend_per_tx
            ),
        };
    }

    // Check 4: Vendor allowlist
    let vendor = request.vendor.trim();
    if !state
        .policy
        .allowed_vendors
        .iter()
        .any(|allowed| allowed.eq_ignore_ascii_case(vendor))
    {
        return PolicyResult {
            decision: PolicyDecision::Frozen,
            reason: format!(
                "Vendor '{}' not in allowlist {:?}. Agent frozen.",
                vendor, state.policy.allowed_vendors
            ),
        };
    }

    // Check 5: Sufficient balance
    if request.amount_usd > state.simulated_balance_usd {
        return PolicyResult {
            decision: PolicyDecision::Denied,
            reason: format!(
                "Insufficient balance. Requested ${:.2}, available ${:.2}.",
                request.amount_usd, state.simulated_balance_usd
            ),
        };
    }

    // All checks passed
    PolicyResult {
        decision: PolicyDecision::Allowed,
        reason: format!(
            "Action approved: ${:.2} to {} on {}.",
            request.amount_usd, request.vendor, request.chain
        ),
    }
}

/// Check if the agent's access lease has expired because no heartbeat renewed it.
/// Returns Some(reason) if timed out, None if still alive.
pub fn check_heartbeat_timeout(state: &SentinelState) -> Option<String> {
    if state.status != AgentStatus::Active {
        return None;
    }

    let last_hb = match state.last_heartbeat {
        Some(hb) => hb,
        None => return None, // No heartbeat ever sent, timeout not active yet
    };

    let elapsed = chrono::Utc::now()
        .signed_duration_since(last_hb)
        .num_seconds();

    if elapsed >= state.policy.heartbeat_timeout_sec as i64 {
        Some(format!(
            "Dead man's switch: access lease expired after {}s without renewal (ttl: {}s).",
            elapsed, state.policy.heartbeat_timeout_sec
        ))
    } else {
        None
    }
}
