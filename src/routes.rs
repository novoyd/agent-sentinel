use axum::{
    extract::{Query, State},
    http::StatusCode,
    Json,
};
use chrono::Utc;
use serde_json::Value;
use std::{collections::HashSet, process::Command};

use crate::audit::log_event;
use crate::ows::{CliBridge, MockBridge, OwsBridge};
use crate::policy::{check_heartbeat_timeout, evaluate_action, normalize_vendor_target_rules};
use crate::state::AppState;
use crate::storage;
use crate::types::*;

/// Create the appropriate OWS bridge (real CLI or mock fallback).
fn make_bridge() -> (Box<dyn OwsBridge>, BridgeMode) {
    let force_mock = std::env::var("SENTINEL_FORCE_MOCK")
        .map(|value| matches!(value.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false);
    if force_mock {
        println!("[sentinel] SENTINEL_FORCE_MOCK enabled, using mock bridge");
        return (Box::new(MockBridge), BridgeMode::Mock);
    }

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

fn lease_expiry_from_now(ttl_sec: u64) -> chrono::DateTime<Utc> {
    Utc::now() + chrono::Duration::seconds(ttl_sec as i64)
}

fn issue_leased_key(
    bridge: &dyn OwsBridge,
    wallet_name: &str,
    policy_id: &str,
    ttl_sec: u64,
) -> Result<(String, chrono::DateTime<Utc>), String> {
    let expires_at = lease_expiry_from_now(ttl_sec);
    let key = bridge.create_api_key(
        "sentinel-agent-key",
        wallet_name,
        policy_id,
        Some(&expires_at.to_rfc3339()),
    )?;

    Ok((key.id, expires_at))
}

fn persist_state_snapshot(state: &SentinelState) {
    if let Err(error) = storage::save_state(state) {
        eprintln!("[sentinel] Failed to persist state: {}", error);
    }
}

fn ensure_https_url(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("https://{}", trimmed)
    }
}

fn summarize_output(output: &str) -> String {
    let compact = output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(3)
        .collect::<Vec<_>>()
        .join(" | ");

    if compact.len() > 220 {
        format!("{}...", &compact[..220])
    } else if compact.is_empty() {
        "No output returned.".to_string()
    } else {
        compact
    }
}

fn should_execute_request(request: &AgentActionRequest) -> bool {
    request.execute_now
        && request.action_type == ActionType::PayApi
        && request.target.target_type == TargetType::HttpHost
}

fn lease_seconds_remaining(state: &SentinelState) -> Option<i64> {
    match (state.lease_expires_at, &state.status) {
        (Some(lease_expiry), AgentStatus::Active) => {
            Some(lease_expiry.signed_duration_since(Utc::now()).num_seconds().max(0))
        }
        _ => None,
    }
}

fn build_status_response(state: &SentinelState) -> StatusResponse {
    let remaining = lease_seconds_remaining(state);
    StatusResponse {
        status: state.status.clone(),
        bridge_mode: state.bridge_mode.clone(),
        agent_wallet: state.agent_wallet.clone(),
        recovery_wallet: state.recovery_wallet.clone(),
        policy: state.policy.clone(),
        simulated_balance_usd: state.simulated_balance_usd,
        total_spent_usd: state.total_spent_usd,
        last_heartbeat: state.last_heartbeat,
        lease_expires_at: state.lease_expires_at,
        heartbeat_seconds_remaining: remaining,
        lease_seconds_remaining: remaining,
        freeze_reason: state.freeze_reason.clone(),
        events: state.events.clone(),
        ows_key_id: state.ows_key_id.clone(),
        ows_policy_id: state.ows_policy_id.clone(),
    }
}

fn normalize_vendors(vendors: &[String]) -> Vec<String> {
    let mut normalized = Vec::new();
    for vendor in vendors {
        let trimmed = vendor.trim().to_ascii_lowercase();
        if !trimmed.is_empty() && !normalized.iter().any(|existing| existing == &trimmed) {
            normalized.push(trimmed);
        }
    }
    normalized
}

fn vendors_from_target_rules(rules: &[VendorTargetRule]) -> Vec<String> {
    let mut vendors = Vec::new();
    for rule in rules {
        let vendor = rule.vendor.trim().to_ascii_lowercase();
        if !vendor.is_empty() && !vendors.iter().any(|existing| existing == &vendor) {
            vendors.push(vendor);
        }
    }
    vendors
}

fn validate_unique_target_rules(rules: &[VendorTargetRule]) -> Result<(), String> {
    let mut seen_vendors = HashSet::new();
    let mut seen_destinations = HashSet::new();

    for rule in rules {
        if rule.allowed_values.len() != 1 {
            return Err("Each service name must map to exactly one destination.".to_string());
        }

        if !seen_vendors.insert(rule.vendor.clone()) {
            return Err(format!("Duplicate service name '{}'.", rule.vendor));
        }

        let destination = rule.allowed_values[0].clone();
        if !seen_destinations.insert(destination.clone()) {
            return Err(format!("Duplicate destination '{}'.", destination));
        }
    }

    Ok(())
}

fn embedded_service_schema(url: &str) -> Option<Value> {
    let normalized = ensure_https_url(url);
    match normalized.as_str() {
        "https://blocksearch.dev/api/entity/search" => Some(serde_json::json!({
            "resource": normalized,
            "description": "Search for entities which can then be used in other queries.",
            "network": "solana",
            "asset": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
            "max_amount_required": "10000",
            "input": {
                "type": "http",
                "method": "GET",
                "discoverable": true,
                "queryParams": {
                    "query": {
                        "type": "string",
                        "description": "The query to search for.",
                        "required": true
                    }
                }
            },
            "used_probe_method": "EMBEDDED",
            "probe_status": 402
        })),
        "https://blocksearch.dev/api/transfers" => Some(serde_json::json!({
            "resource": normalized,
            "description": "Get transfers for an address or entity with configurable filters.",
            "network": "solana",
            "asset": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
            "max_amount_required": "10000",
            "input": {
                "type": "http",
                "method": "GET",
                "discoverable": true,
                "queryParams": {
                    "base": { "type": "string", "description": "Entity or address to inspect." },
                    "limit": { "type": "string", "description": "Maximum number of results to return." }
                }
            },
            "used_probe_method": "EMBEDDED",
            "probe_status": 402
        })),
        "https://blocksearch.dev/api/insights/list" => Some(serde_json::json!({
            "resource": normalized,
            "description": "Get list of insights about entities, chains, tokens, and more with configurable filters.",
            "network": "solana",
            "asset": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
            "max_amount_required": "10000",
            "input": {
                "type": "http",
                "method": "GET",
                "discoverable": true,
                "queryParams": {
                    "searchQuery": { "type": "string", "description": "Search query to filter insights" }
                }
            },
            "used_probe_method": "EMBEDDED",
            "probe_status": 402
        })),
        "https://blocksearch.dev/api/insights/trending" => Some(serde_json::json!({
            "resource": normalized,
            "description": "Get trending insights in the blockchain space.",
            "network": "solana",
            "asset": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
            "max_amount_required": "10000",
            "input": {
                "type": "http",
                "method": "GET",
                "discoverable": true
            },
            "used_probe_method": "EMBEDDED",
            "probe_status": 402
        })),
        "https://emc2ai.io/x402/einstein/report" => Some(serde_json::json!({
            "resource": normalized,
            "description": "Access to /x402/einstein/report",
            "network": "solana",
            "asset": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
            "max_amount_required": "500000",
            "input": {
                "type": "http",
                "method": "POST",
                "bodyType": "json",
                "bodyFields": {
                    "prompt": {
                        "type": "string",
                        "required": true,
                        "description": "The prompt or question to send to Einstein AI agent"
                    },
                    "roomId": {
                        "type": "string",
                        "description": "Optional room ID for conversation context"
                    },
                    "userId": {
                        "type": "string",
                        "description": "Optional user ID for tracking"
                    }
                },
                "discoverable": true
            },
            "used_probe_method": "EMBEDDED",
            "probe_status": 402
        })),
        "https://dev-api2.xhashtag.io/api/v1/proxy/0ccb65df-d937-423c-946b-6967bf94a2f7/twitter-reach" => Some(serde_json::json!({
            "resource": normalized,
            "description": "Trend Cabal - X Swarm View Blast",
            "network": "solana",
            "asset": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
            "max_amount_required": "1000",
            "input": {
                "type": "http",
                "method": "POST",
                "discoverable": true
            },
            "used_probe_method": "EMBEDDED",
            "probe_status": 402
        })),
        "https://x402-next.netlify.app/protected" => Some(serde_json::json!({
            "resource": normalized,
            "description": "Access to protected content",
            "network": "base",
            "asset": "0x833589fCD6eDb6E08f4c7C32D4f71b54bdA02913",
            "max_amount_required": "100",
            "input": {
                "type": "http",
                "method": "GET",
                "discoverable": true
            },
            "used_probe_method": "EMBEDDED",
            "probe_status": 402
        })),
        _ => None,
    }
}

#[derive(serde::Deserialize)]
pub struct ServiceSchemaQuery {
    url: String,
}

fn probe_service(url: &str, method: &str) -> Result<(u16, String), String> {
    let output = Command::new("curl")
        .args([
            "-sS",
            "-X",
            method,
            "-w",
            "\n__STATUS__:%{http_code}",
            url,
        ])
        .output()
        .map_err(|error| format!("Failed to run curl: {}", error))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            "curl command failed".to_string()
        } else {
            stderr
        });
    }

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let (body, status_str) = stdout
        .rsplit_once("\n__STATUS__:")
        .ok_or_else(|| "Could not parse curl status output.".to_string())?;
    let status = status_str
        .trim()
        .parse::<u16>()
        .map_err(|error| format!("Invalid status code from curl probe: {}", error))?;

    Ok((status, body.trim().to_string()))
}

fn discover_service_schema(url: &str) -> Result<Value, String> {
    if std::env::var("SENTINEL_FORCE_MOCK")
        .map(|value| matches!(value.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false)
    {
        if let Some(schema) = embedded_service_schema(url) {
            return Ok(schema);
        }
    }

    let (get_status, get_body) = probe_service(url, "GET")?;
    let (status, body, used_method) = if get_status == StatusCode::METHOD_NOT_ALLOWED.as_u16()
        && get_body.to_ascii_lowercase().contains("use post")
    {
        let (post_status, post_body) = probe_service(url, "POST")?;
        (post_status, post_body, "POST")
    } else {
        (get_status, get_body, "GET")
    };

    let payload: Value = serde_json::from_str(&body)
        .map_err(|error| format!("Failed to parse service probe JSON: {}", error))?;

    let accepts = payload
        .get("accepts")
        .and_then(Value::as_array)
        .ok_or_else(|| "Service probe did not return x402 accepts metadata.".to_string())?;

    let accept = accepts
        .iter()
        .find(|entry| entry.get("network").and_then(Value::as_str) == Some("solana"))
        .or_else(|| accepts.first())
        .ok_or_else(|| "Service probe returned no supported payment options.".to_string())?;

    let input = accept
        .get("outputSchema")
        .and_then(|schema| schema.get("input"))
        .cloned()
        .unwrap_or_else(|| serde_json::json!({ "type": "http", "method": used_method }));

    Ok(serde_json::json!({
        "resource": accept.get("resource").cloned().unwrap_or_else(|| Value::String(url.to_string())),
        "description": accept.get("description").cloned().unwrap_or(Value::Null),
        "network": accept.get("network").cloned().unwrap_or(Value::Null),
        "asset": accept.get("asset").cloned().unwrap_or(Value::Null),
        "max_amount_required": accept.get("maxAmountRequired").cloned().unwrap_or(Value::Null),
        "input": input,
        "used_probe_method": used_method,
        "probe_status": status
    }))
}

// --- GET /api/presets/solana-x402 ---

pub async fn solana_x402_preset() -> Json<Value> {
    let payload: Value = serde_json::from_str(include_str!("../data/solana-x402-services.json"))
        .expect("embedded Solana x402 preset JSON must be valid");
    Json(payload)
}

pub async fn base_x402_demo_preset() -> Json<Value> {
    let payload: Value = serde_json::from_str(include_str!("../data/base-x402-demo-services.json"))
        .expect("embedded Base x402 demo JSON must be valid");
    Json(payload)
}

// --- GET /api/service-schema ---

pub async fn service_schema(
    Query(query): Query<ServiceSchemaQuery>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let url = ensure_https_url(&query.url);
    let schema = discover_service_schema(&url)
        .map_err(|error| (StatusCode::BAD_GATEWAY, format!("Failed to inspect service: {}", error)))?;
    Ok(Json(schema))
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
    state.lease_expires_at = None;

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
    let key_info = issue_leased_key(
        bridge.as_ref(),
        &agent_wallet.name,
        policy_id,
        Policy::default().heartbeat_timeout_sec,
    );
    let (ows_key_id, lease_expires_at) = match &key_info {
        Ok((key_id, expires_at)) => {
            println!(
                "[sentinel] OWS API key created: {} (expires at {})",
                key_id,
                expires_at.to_rfc3339()
            );
            (Some(key_id.clone()), Some(*expires_at))
        }
        Err(e) => {
            println!("[sentinel] OWS key creation failed (non-fatal): {}", e);
            (None, None)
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
    s.lease_expires_at = lease_expires_at;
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
    persist_state_snapshot(&s);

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
    let mut state_changed = false;

    // Heartbeat timeout check: if timed out and still active, freeze
    if let Some(reason) = check_heartbeat_timeout(&s) {
        if s.status == AgentStatus::Active {
            freeze_agent(&mut s, reason, None, None);
            state_changed = true;
        }
    }

    if state_changed {
        persist_state_snapshot(&s);
    }

    Json(build_status_response(&s))
}

// --- POST /api/agent-action ---

pub async fn agent_action(
    State(state): State<AppState>,
    Json(request): Json<AgentActionRequest>,
) -> Json<ActionResponse> {
    let mut s = state.write().await;

    let result = evaluate_action(&s, &request);
    let mut execution = None;

    match result.decision {
        PolicyDecision::Allowed => {
            let (bridge, bridge_mode) = make_bridge();
            s.bridge_mode = bridge_mode;

            if should_execute_request(&request) {
                if let Some((wallet_name, wallet_chain)) = s
                    .agent_wallet
                    .as_ref()
                    .map(|wallet| (wallet.name.clone(), wallet.chain.clone()))
                {
                    let method = request.http_method.trim().to_ascii_uppercase();
                    let method = if method.is_empty() { "GET".to_string() } else { method };
                    let url = ensure_https_url(&request.target.target_value);
                    println!("[sentinel] Executing x402 request: {} {}", method, url);

                    match bridge.pay_request(&wallet_name, &url, &method, request.http_body.as_deref()) {
                        Ok(output) => {
                            s.simulated_balance_usd -= request.amount_usd;
                            s.total_spent_usd += request.amount_usd;

                            let proof_msg = format!(
                                "executed:{}:{}:{}:{}",
                                request.vendor, request.amount_usd, request.chain, url
                            );
                            match bridge.sign_message(&wallet_name, &wallet_chain, &proof_msg) {
                                Ok(sig) => println!("[sentinel] Action signed: {}...", &sig[..16.min(sig.len())]),
                                Err(e) => println!("[sentinel] Action signing failed (non-fatal): {}", e),
                            }

                            let summary = summarize_output(&output);
                            println!("[sentinel] x402 execution succeeded: {}", summary);
                            execution = Some(ActionExecution {
                                attempted: true,
                                succeeded: true,
                                method: method.clone(),
                                url: url.clone(),
                                summary: summary.clone(),
                            });

                            log_event(
                                &mut s,
                                EventType::ActionExecuted,
                                EventSeverity::Info,
                                &format!(
                                    "Action approved and executed via OWS x402: {} {} ({})",
                                    method, url, summary
                                ),
                                Some(request.clone()),
                                Some(PolicyDecision::Allowed),
                            );
                        }
                        Err(error) => {
                            let summary = summarize_output(&error);
                            println!("[sentinel] x402 execution failed: {}", summary);
                            execution = Some(ActionExecution {
                                attempted: true,
                                succeeded: false,
                                method: method.clone(),
                                url: url.clone(),
                                summary: summary.clone(),
                            });

                            log_event(
                                &mut s,
                                EventType::ActionExecutionFailed,
                                EventSeverity::Warning,
                                &format!(
                                    "Action passed policy but downstream x402 execution failed for {} {} ({})",
                                    method, url, summary
                                ),
                                Some(request.clone()),
                                Some(PolicyDecision::Allowed),
                            );
                        }
                    }
                } else {
                    log_event(
                        &mut s,
                        EventType::ActionExecutionFailed,
                        EventSeverity::Warning,
                        "Action passed policy but no agent wallet was available for execution.",
                        Some(request.clone()),
                        Some(PolicyDecision::Allowed),
                    );
                }
            } else {
                s.simulated_balance_usd -= request.amount_usd;
                s.total_spent_usd += request.amount_usd;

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
                    Some(request.clone()),
                    Some(PolicyDecision::Allowed),
                );
            }
        }
        PolicyDecision::Denied => {
            log_event(
                &mut s,
                EventType::ActionDenied,
                EventSeverity::Warning,
                &result.reason,
                Some(request.clone()),
                Some(PolicyDecision::Denied),
            );
        }
        PolicyDecision::Frozen => {
            freeze_agent(
                &mut s,
                result.reason.clone(),
                Some(request.clone()),
                Some(PolicyDecision::Frozen),
            );
        }
    }
    persist_state_snapshot(&s);

    let response_reason = match &execution {
        Some(execution) if execution.succeeded => format!(
            "{} Downstream execution succeeded: {}",
            result.reason, execution.summary
        ),
        Some(execution) => format!(
            "{} Downstream execution failed: {}",
            result.reason, execution.summary
        ),
        None => result.reason,
    };

    Json(ActionResponse {
        decision: result.decision,
        reason: response_reason,
        simulated_balance_usd: s.simulated_balance_usd,
        status: s.status.clone(),
        execution,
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

    let (bridge, bridge_mode) = make_bridge();
    s.bridge_mode = bridge_mode;

    let old_key_id = s.ows_key_id.clone();
    let renewal_result = match (&s.agent_wallet, &s.ows_policy_id) {
        (Some(wallet), Some(policy_id)) => issue_leased_key(
            bridge.as_ref(),
            &wallet.name,
            policy_id,
            s.policy.heartbeat_timeout_sec,
        ),
        _ => Err("Missing wallet or policy for lease renewal.".to_string()),
    };

    let (new_key_id, lease_expires_at) = match renewal_result {
        Ok((key_id, expires_at)) => (key_id, expires_at),
        Err(error) => {
            println!("[sentinel] Lease renewal failed: {}", error);
            return Json(HeartbeatResponse {
                acknowledged: false,
                reason: Some(format!("Failed to renew access lease: {}", error)),
                next_deadline_sec: s
                    .lease_expires_at
                    .map(|expiry| (expiry.signed_duration_since(Utc::now()).num_seconds()).max(0) as u64),
                lease_ttl_sec: None,
            });
        }
    };

    if let Some(key_id) = old_key_id.as_deref() {
        match bridge.revoke_api_key(key_id) {
            Ok(()) => println!("[sentinel] Previous OWS API key {} revoked during renewal", key_id),
            Err(e) => println!("[sentinel] Previous key revoke during renewal failed: {}", e),
        }
    }

    s.last_heartbeat = Some(Utc::now());
    s.lease_expires_at = Some(lease_expires_at);
    s.ows_key_id = Some(new_key_id.clone());

    log_event(
        &mut s,
        EventType::HeartbeatReceived,
        EventSeverity::Info,
        &format!(
            "Access lease renewed. Fresh OWS key {} valid until {}.",
            new_key_id,
            lease_expires_at.to_rfc3339()
        ),
        None,
        None,
    );
    persist_state_snapshot(&s);

    Json(HeartbeatResponse {
        acknowledged: true,
        reason: None,
        next_deadline_sec: Some(s.policy.heartbeat_timeout_sec),
        lease_ttl_sec: Some(s.policy.heartbeat_timeout_sec),
    })
}

// --- POST /api/policy ---

pub async fn update_policy(
    State(state): State<AppState>,
    Json(request): Json<PolicyUpdateRequest>,
) -> Result<Json<StatusResponse>, (StatusCode, String)> {
    let mut s = state.write().await;

    println!(
        "[sentinel] Policy update requested: max_spend_per_tx={:?}, heartbeat_timeout_sec={:?}, allowed_vendors={:?}, allowed_vendor_targets={:?}",
        request.max_spend_per_tx,
        request.heartbeat_timeout_sec,
        request.allowed_vendors,
        request.allowed_vendor_targets
    );

    let mut next_policy = s.policy.clone();

    if let Some(max_spend_per_tx) = request.max_spend_per_tx {
        if !max_spend_per_tx.is_finite() || max_spend_per_tx <= 0.0 {
            return Err((StatusCode::BAD_REQUEST, "max_spend_per_tx must be a positive finite number.".to_string()));
        }
        next_policy.max_spend_per_tx = max_spend_per_tx;
    }

    if let Some(heartbeat_timeout_sec) = request.heartbeat_timeout_sec {
        if heartbeat_timeout_sec == 0 {
            return Err((StatusCode::BAD_REQUEST, "heartbeat_timeout_sec must be greater than 0.".to_string()));
        }
        next_policy.heartbeat_timeout_sec = heartbeat_timeout_sec;
    }

    if let Some(allowed_vendors) = request.allowed_vendors {
        let normalized = normalize_vendors(&allowed_vendors);
        if normalized.is_empty() {
            return Err((StatusCode::BAD_REQUEST, "allowed_vendors must contain at least one non-empty vendor.".to_string()));
        }
        next_policy.allowed_vendors = normalized;
    }

    let target_rules_updated = request.allowed_vendor_targets.is_some();

    if let Some(allowed_vendor_targets) = request.allowed_vendor_targets {
        let normalized_rules = normalize_vendor_target_rules(&allowed_vendor_targets);
        if normalized_rules.is_empty() {
            return Err((StatusCode::BAD_REQUEST, "allowed_vendor_targets must contain at least one valid vendor target rule.".to_string()));
        }

        validate_unique_target_rules(&normalized_rules)
            .map_err(|message| (StatusCode::BAD_REQUEST, message))?;

        let target_rule_vendors = vendors_from_target_rules(&normalized_rules);
        if !target_rule_vendors.iter().all(|vendor| next_policy.allowed_vendors.iter().any(|allowed| allowed == vendor)) {
            return Err((
                StatusCode::BAD_REQUEST,
                "Every target rule vendor must also appear in allowed_vendors.".to_string(),
            ));
        }

        next_policy.allowed_vendor_targets = normalized_rules;
    }

    if !target_rules_updated {
        next_policy.allowed_vendor_targets
            .retain(|rule| next_policy.allowed_vendors.iter().any(|allowed| allowed == &rule.vendor));
    }

    let ttl_changed = next_policy.heartbeat_timeout_sec != s.policy.heartbeat_timeout_sec;
    let previous_key_id = s.ows_key_id.clone();

    if ttl_changed && s.status == AgentStatus::Active {
        let (bridge, bridge_mode) = make_bridge();
        s.bridge_mode = bridge_mode;

        let (new_key_id, lease_expires_at) = match (&s.agent_wallet, &s.ows_policy_id) {
            (Some(wallet), Some(policy_id)) => issue_leased_key(
                bridge.as_ref(),
                &wallet.name,
                policy_id,
                next_policy.heartbeat_timeout_sec,
            )
            .map_err(|error| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("Failed to rotate OWS key for new lease ttl: {}", error),
                )
            })?,
            _ => {
                return Err((
                    StatusCode::BAD_REQUEST,
                    "Cannot rotate lease without an initialized wallet and policy.".to_string(),
                ))
            }
        };

        if let Some(old_key_id) = previous_key_id.as_deref() {
            if let Err(error) = bridge.revoke_api_key(old_key_id) {
                eprintln!("[sentinel] Failed to revoke previous OWS key during policy update: {}", error);
            }
        }

        s.ows_key_id = Some(new_key_id.clone());
        s.lease_expires_at = Some(lease_expires_at);
        s.last_heartbeat = Some(Utc::now());

        log_event(
            &mut s,
            EventType::KeyReissued,
            EventSeverity::Info,
            &format!(
                "Lease ttl updated to {}s. Fresh OWS API key issued: {}.",
                next_policy.heartbeat_timeout_sec,
                new_key_id
            ),
            None,
            None,
        );
    }

    s.policy = next_policy.clone();

    log_event(
        &mut s,
        EventType::PolicyUpdated,
        EventSeverity::Info,
        &format!(
            "Operator updated policy. max/tx=${:.2}, lease_ttl={}s, vendors={:?}, target_rules={}.",
            next_policy.max_spend_per_tx,
            next_policy.heartbeat_timeout_sec,
            next_policy.allowed_vendors,
            next_policy.allowed_vendor_targets.len()
        ),
        None,
        None,
    );

    persist_state_snapshot(&s);
    println!("[sentinel] Policy updated successfully");

    Ok(Json(build_status_response(&s)))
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
            match issue_leased_key(
                bridge.as_ref(),
                &wallet.name,
                policy_id,
                s.policy.heartbeat_timeout_sec,
            ) {
                Ok((key_id, expires_at)) => {
                    println!(
                        "[sentinel] New OWS API key issued: {} (expires at {})",
                        key_id,
                        expires_at.to_rfc3339()
                    );
                    s.lease_expires_at = Some(expires_at);
                    Some(key_id)
                }
                Err(e) => {
                    println!("[sentinel] Key reissue failed: {}", e);
                    s.lease_expires_at = None;
                    None
                }
            }
        }
        _ => {
            s.lease_expires_at = None;
            None
        }
    };

    // Restore active state
    s.status = AgentStatus::Active;
    s.freeze_reason = None;
    s.last_heartbeat = Some(Utc::now()); // Reset the heartbeat clock
    s.ows_key_id = new_key_id.clone();

    let lease_ttl_sec = s.policy.heartbeat_timeout_sec;
    if let Some(key_id) = &new_key_id {
        log_event(
            &mut s,
            EventType::KeyReissued,
            EventSeverity::Info,
            &format!(
                "Fresh OWS API key issued: {}. Access lease restored for {}s.",
                key_id,
                lease_ttl_sec
            ),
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
    persist_state_snapshot(&s);

    Json(UnfreezeResponse {
        status: s.status.clone(),
        new_key_id,
        reason: "Agent unfrozen. Fresh API key issued. Access lease reset.".to_string(),
    })
}

// --- POST /api/recover ---

pub async fn recover(
    State(state): State<AppState>,
) -> Result<Json<RecoveryResponse>, (StatusCode, String)> {
    let mut s = state.write().await;

    if s.status != AgentStatus::Frozen {
        return Err((
            StatusCode::BAD_REQUEST,
            "Recovery inspection is only available while the agent is frozen.".to_string(),
        ));
    }

    let agent_wallet = s
        .agent_wallet
        .clone()
        .ok_or((StatusCode::BAD_REQUEST, "Agent wallet is missing.".to_string()))?;

    let recovery_wallet = s.recovery_wallet.clone();

    let (bridge, bridge_mode) = make_bridge();
    s.bridge_mode = bridge_mode;

    let balance_output = bridge
        .fund_balance(&agent_wallet.name, &agent_wallet.chain)
        .map_err(|error| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed to inspect recoverable balances: {}", error),
            )
        })?;

    let summary = summarize_output(&balance_output);
    let reason = if balance_output.to_ascii_lowercase().contains("no tokens found") {
        format!(
            "Recovery inspection complete. No sweepable assets were found in wallet {}.",
            agent_wallet.address
        )
    } else {
        format!(
            "Recovery inspection captured current balances for wallet {}. Manual or chain-specific sweep to {} is still required.",
            agent_wallet.address,
            recovery_wallet
                .as_ref()
                .map(|wallet| wallet.address.as_str())
                .unwrap_or("the recovery wallet")
        )
    };

    log_event(
        &mut s,
        EventType::RecoveryPrepared,
        EventSeverity::Info,
        &format!("Recovery inspection prepared: {}", summary),
        None,
        None,
    );
    persist_state_snapshot(&s);

    Ok(Json(RecoveryResponse {
        status: s.status.clone(),
        recovery_wallet,
        swept: false,
        balance_snapshot: Some(balance_output),
        reason,
    }))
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
    persist_state_snapshot(&s);

    Json(ResetResponse {
        reset: true,
        status: s.status.clone(),
        events: s.events.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::validate_unique_target_rules;
    use crate::types::{TargetType, VendorTargetRule};

    #[test]
    fn unique_target_rules_pass_validation() {
        let rules = vec![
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
        ];

        assert!(validate_unique_target_rules(&rules).is_ok());
    }

    #[test]
    fn duplicate_vendor_is_rejected() {
        let rules = vec![
            VendorTargetRule {
                vendor: "openai".to_string(),
                target_type: TargetType::HttpHost,
                allowed_values: vec!["api.openai.com".to_string()],
            },
            VendorTargetRule {
                vendor: "openai".to_string(),
                target_type: TargetType::HttpHost,
                allowed_values: vec!["api.openai.com".to_string()],
            },
        ];

        let result = validate_unique_target_rules(&rules);

        assert!(result.is_err());
        assert!(result.unwrap_err().contains("Duplicate service name"));
    }

    #[test]
    fn duplicate_destination_is_rejected() {
        let rules = vec![
            VendorTargetRule {
                vendor: "openai".to_string(),
                target_type: TargetType::HttpHost,
                allowed_values: vec!["api.openai.com".to_string()],
            },
            VendorTargetRule {
                vendor: "my-openai-proxy".to_string(),
                target_type: TargetType::HttpHost,
                allowed_values: vec!["api.openai.com".to_string()],
            },
        ];

        let result = validate_unique_target_rules(&rules);

        assert!(result.is_err());
        assert!(result.unwrap_err().contains("Duplicate destination"));
    }

    #[test]
    fn same_host_with_different_paths_is_allowed() {
        let rules = vec![
            VendorTargetRule {
                vendor: "blocksearch-transfers".to_string(),
                target_type: TargetType::HttpHost,
                allowed_values: vec!["blocksearch.dev/api/transfers".to_string()],
            },
            VendorTargetRule {
                vendor: "blocksearch-entity-search".to_string(),
                target_type: TargetType::HttpHost,
                allowed_values: vec!["blocksearch.dev/api/entity/search".to_string()],
            },
        ];

        assert!(validate_unique_target_rules(&rules).is_ok());
    }
}
