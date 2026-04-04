use crate::types::{
    ActionTarget, AgentActionRequest, AgentStatus, PolicyDecision, PolicyResult, SentinelState,
    TargetType, VendorTargetRule,
};

pub fn normalize_target_value(target_type: &TargetType, value: &str) -> String {
    let trimmed = value.trim();
    match target_type {
        TargetType::HttpHost => {
            let without_scheme = trimmed.split("://").nth(1).unwrap_or(trimmed);
            let without_query = without_scheme
                .split(['?', '#'])
                .next()
                .unwrap_or(without_scheme)
                .trim();
            let mut parts = without_query.splitn(2, '/');
            let host_port = parts.next().unwrap_or("").trim();
            let path = parts.next().unwrap_or("").trim();
            let host = host_port
                .split(':')
                .next()
                .unwrap_or(host_port)
                .trim()
                .to_ascii_lowercase();

            if host.is_empty() {
                return String::new();
            }

            let normalized_path = path.trim_matches('/');
            if normalized_path.is_empty() {
                host
            } else {
                format!("{host}/{normalized_path}")
            }
        }
        TargetType::WalletAddress | TargetType::ContractAddress | TargetType::Unknown => {
            trimmed.to_ascii_lowercase()
        }
    }
}

pub fn normalize_vendor_target_rules(rules: &[VendorTargetRule]) -> Vec<VendorTargetRule> {
    let mut normalized: Vec<VendorTargetRule> = Vec::new();

    for rule in rules {
        let vendor = rule.vendor.trim().to_ascii_lowercase();
        if vendor.is_empty() {
            continue;
        }

        let values: Vec<String> = rule
            .allowed_values
            .iter()
            .map(|value| normalize_target_value(&rule.target_type, value))
            .filter(|value| !value.is_empty())
            .collect();

        if values.is_empty() {
            continue;
        }

        if let Some(existing) = normalized.iter_mut().find(|existing| {
            existing.vendor == vendor && existing.target_type == rule.target_type
        }) {
            for value in values {
                if !existing.allowed_values.iter().any(|existing_value| existing_value == &value) {
                    existing.allowed_values.push(value);
                }
            }
        } else {
            normalized.push(VendorTargetRule {
                vendor,
                target_type: rule.target_type.clone(),
                allowed_values: values,
            });
        }
    }

    normalized
}

fn matching_target_rule<'a>(
    state: &'a SentinelState,
    vendor: &str,
    target: &ActionTarget,
) -> Option<&'a VendorTargetRule> {
    state.policy.allowed_vendor_targets.iter().find(|rule| {
        rule.vendor.eq_ignore_ascii_case(vendor) && rule.target_type == target.target_type
    })
}

fn target_rule_matches(allowed_value: &str, request_value: &str, target_type: &TargetType) -> bool {
    match target_type {
        TargetType::HttpHost => {
            request_value == allowed_value
                || request_value
                    .strip_prefix(allowed_value)
                    .is_some_and(|suffix| suffix.starts_with('/'))
        }
        TargetType::WalletAddress | TargetType::ContractAddress | TargetType::Unknown => {
            request_value == allowed_value
        }
    }
}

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

    if request.target.target_type == TargetType::Unknown {
        return PolicyResult {
            decision: PolicyDecision::Denied,
            reason: "Action target type is required.".to_string(),
        };
    }

    let normalized_target = normalize_target_value(&request.target.target_type, &request.target.target_value);
    if normalized_target.is_empty() {
        return PolicyResult {
            decision: PolicyDecision::Denied,
            reason: "Action target value is required.".to_string(),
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

    // Check 5: Concrete target verification for the vendor
    let Some(rule) = matching_target_rule(state, vendor, &request.target) else {
        return PolicyResult {
            decision: PolicyDecision::Frozen,
            reason: format!(
                "No verified target rule found for vendor '{}' with target type {:?}. Agent frozen.",
                vendor,
                request.target.target_type
            ),
        };
    };

    if !rule
        .allowed_values
        .iter()
        .any(|allowed_value| target_rule_matches(allowed_value, &normalized_target, &request.target.target_type))
    {
        return PolicyResult {
            decision: PolicyDecision::Frozen,
            reason: format!(
                "Target '{}' is not an approved destination for vendor '{}'. Allowed targets: {:?}. Agent frozen.",
                normalized_target,
                vendor,
                rule.allowed_values
            ),
        };
    }

    // Check 6: Sufficient balance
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
            "Action approved: ${:.2} to {} via {} on {}.",
            request.amount_usd, request.vendor, normalized_target, request.chain
        ),
    }
}

/// Check if the agent's access lease has expired because no heartbeat renewed it.
/// Returns Some(reason) if timed out, None if still alive.
pub fn check_heartbeat_timeout(state: &SentinelState) -> Option<String> {
    if state.status != AgentStatus::Active {
        return None;
    }

    let lease_expires_at = match state.lease_expires_at {
        Some(expiry) => expiry,
        None => return None, // No active lease to check
    };

    let remaining = lease_expires_at
        .signed_duration_since(chrono::Utc::now())
        .num_seconds();

    if remaining <= 0 {
        Some(format!(
            "Dead man's switch: access lease expired after missing renewal for {}s (ttl: {}s).",
            state.policy.heartbeat_timeout_sec,
            state.policy.heartbeat_timeout_sec
        ))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Policy, SentinelState, TargetType, VendorTargetRule};
    use chrono::{Duration, Utc};

    fn active_state() -> SentinelState {
        SentinelState {
            status: AgentStatus::Active,
            policy: Policy {
                max_spend_per_tx: 25.0,
                allowed_vendors: vec!["openai".to_string(), "firecrawl".to_string()],
                allowed_vendor_targets: vec![
                    VendorTargetRule {
                        vendor: "openai".to_string(),
                        target_type: TargetType::HttpHost,
                        allowed_values: vec!["api.openai.com".to_string()],
                    },
                    VendorTargetRule {
                        vendor: "firecrawl".to_string(),
                        target_type: TargetType::HttpHost,
                        allowed_values: vec!["api.firecrawl.dev".to_string()],
                    },
                ],
                heartbeat_timeout_sec: 30,
            },
            simulated_balance_usd: 100.0,
            lease_expires_at: Some(Utc::now() + Duration::seconds(30)),
            ..SentinelState::default()
        }
    }

    #[test]
    fn normalize_http_host_preserves_meaningful_path_but_removes_query_and_port() {
        let normalized = normalize_target_value(
            &TargetType::HttpHost,
            "https://API.OpenAI.com:443/v1/chat/completions?model=gpt-5",
        );

        assert_eq!(normalized, "api.openai.com/v1/chat/completions");
    }

    #[test]
    fn normalize_vendor_target_rules_keeps_distinct_host_and_path_destinations() {
        let rules = vec![
            VendorTargetRule {
                vendor: " OpenAI ".to_string(),
                target_type: TargetType::HttpHost,
                allowed_values: vec!["https://api.openai.com/v1".to_string()],
            },
            VendorTargetRule {
                vendor: "openai".to_string(),
                target_type: TargetType::HttpHost,
                allowed_values: vec!["api.openai.com".to_string()],
            },
        ];

        let normalized = normalize_vendor_target_rules(&rules);

        assert_eq!(normalized.len(), 1);
        assert_eq!(normalized[0].vendor, "openai");
        assert_eq!(
            normalized[0].allowed_values,
            vec!["api.openai.com/v1".to_string(), "api.openai.com".to_string()]
        );
    }

    #[test]
    fn evaluate_action_allows_known_vendor_and_target() {
        let state = active_state();
        let request = AgentActionRequest {
            action_type: crate::types::ActionType::PayApi,
            vendor: "openai".to_string(),
            target: ActionTarget {
                target_type: TargetType::HttpHost,
                target_value: "https://api.openai.com/v1".to_string(),
            },
            amount_usd: 5.0,
            chain: "solana".to_string(),
            reason: "safe".to_string(),
        };

        let result = evaluate_action(&state, &request);

        assert_eq!(result.decision, PolicyDecision::Allowed);
        assert!(result.reason.contains("api.openai.com"));
    }

    #[test]
    fn evaluate_action_allows_same_host_when_rule_is_more_general_than_request_path() {
        let state = active_state();
        let request = AgentActionRequest {
            action_type: crate::types::ActionType::PayApi,
            vendor: "openai".to_string(),
            target: ActionTarget {
                target_type: TargetType::HttpHost,
                target_value: "https://api.openai.com/v1/chat/completions".to_string(),
            },
            amount_usd: 3.0,
            chain: "solana".to_string(),
            reason: "nested path".to_string(),
        };

        let result = evaluate_action(&state, &request);

        assert_eq!(result.decision, PolicyDecision::Allowed);
    }

    #[test]
    fn evaluate_action_freezes_known_vendor_with_bad_target() {
        let state = active_state();
        let request = AgentActionRequest {
            action_type: crate::types::ActionType::PayApi,
            vendor: "openai".to_string(),
            target: ActionTarget {
                target_type: TargetType::HttpHost,
                target_value: "evil.example".to_string(),
            },
            amount_usd: 5.0,
            chain: "solana".to_string(),
            reason: "bad target".to_string(),
        };

        let result = evaluate_action(&state, &request);

        assert_eq!(result.decision, PolicyDecision::Frozen);
        assert!(result.reason.contains("not an approved destination"));
    }

    #[test]
    fn heartbeat_timeout_triggers_when_lease_has_expired() {
        let mut state = active_state();
        state.lease_expires_at = Some(Utc::now() - Duration::seconds(1));

        let result = check_heartbeat_timeout(&state);

        assert!(result.is_some());
        assert!(result.unwrap().contains("access lease expired"));
    }
}
