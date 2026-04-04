use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

// --- Agent Action Request (what the agent wants to do) ---

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentActionRequest {
    pub action_type: ActionType,
    pub vendor: String,
    #[serde(default)]
    pub target: ActionTarget,
    pub amount_usd: f64,
    pub chain: String,
    pub reason: String,
    #[serde(default)]
    pub execute_now: bool,
    #[serde(default = "default_http_method")]
    pub http_method: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub http_body: Option<String>,
}

fn default_http_method() -> String {
    "GET".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum ActionType {
    PayApi,
    SendFunds,
    SwapTokens,
    BuyService,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ActionTarget {
    pub target_type: TargetType,
    pub target_value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "snake_case")]
pub enum TargetType {
    #[default]
    Unknown,
    HttpHost,
    WalletAddress,
    ContractAddress,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct VendorTargetRule {
    pub vendor: String,
    pub target_type: TargetType,
    pub allowed_values: Vec<String>,
}

fn default_vendor_target_rules() -> Vec<VendorTargetRule> {
    vec![
        VendorTargetRule {
            vendor: "openai".to_string(),
            target_type: TargetType::HttpHost,
            allowed_values: vec!["api.openai.com".to_string()],
        },
        VendorTargetRule {
            vendor: "allium".to_string(),
            target_type: TargetType::HttpHost,
            allowed_values: vec!["api.allium.so".to_string()],
        },
        VendorTargetRule {
            vendor: "firecrawl".to_string(),
            target_type: TargetType::HttpHost,
            allowed_values: vec!["api.firecrawl.dev".to_string()],
        },
    ]
}

// --- Policy ---

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Policy {
    pub max_spend_per_tx: f64,
    pub allowed_vendors: Vec<String>,
    #[serde(default = "default_vendor_target_rules")]
    pub allowed_vendor_targets: Vec<VendorTargetRule>,
    pub heartbeat_timeout_sec: u64,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            max_spend_per_tx: 25.0,
            allowed_vendors: vec![
                "openai".to_string(),
                "allium".to_string(),
                "firecrawl".to_string(),
            ],
            allowed_vendor_targets: default_vendor_target_rules(),
            heartbeat_timeout_sec: 30,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct PolicyUpdateRequest {
    pub max_spend_per_tx: Option<f64>,
    pub allowed_vendors: Option<Vec<String>>,
    pub allowed_vendor_targets: Option<Vec<VendorTargetRule>>,
    pub heartbeat_timeout_sec: Option<u64>,
}

// --- Policy Decision ---

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum PolicyDecision {
    Allowed,
    Denied,
    Frozen,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicyResult {
    pub decision: PolicyDecision,
    pub reason: String,
}

// --- Agent State ---

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum AgentStatus {
    Uninitialized,
    Active,
    Frozen,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum BridgeMode {
    Unknown,
    Cli,
    Mock,
}

// --- Wallet Info (mock-friendly) ---

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WalletInfo {
    pub name: String,
    pub address: String,
    pub chain: String,
}

// --- Audit Events ---

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum EventType {
    SetupCompleted,
    HeartbeatReceived,
    ActionAllowed,
    ActionExecuted,
    ActionExecutionFailed,
    ActionDenied,
    PolicyUpdated,
    AgentFrozen,
    AgentUnfrozen,
    KeyReissued,
    ResetCompleted,
    RecoveryPrepared,
    RecoverySwept,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum EventSeverity {
    Info,
    Warning,
    Critical,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEvent {
    pub id: String,
    pub timestamp: DateTime<Utc>,
    pub event_type: EventType,
    pub severity: EventSeverity,
    pub description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<AgentActionRequest>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub policy_decision: Option<PolicyDecision>,
}

// --- Top-level Sentinel State ---

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SentinelState {
    pub status: AgentStatus,
    pub bridge_mode: BridgeMode,
    pub agent_wallet: Option<WalletInfo>,
    pub recovery_wallet: Option<WalletInfo>,
    pub policy: Policy,
    pub simulated_balance_usd: f64,
    pub total_spent_usd: f64,
    pub last_heartbeat: Option<DateTime<Utc>>,
    pub lease_expires_at: Option<DateTime<Utc>>,
    pub freeze_reason: Option<String>,
    pub events: Vec<AuditEvent>,
    /// OWS API key ID - stored so we can revoke it on freeze
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ows_key_id: Option<String>,
    /// OWS policy ID - stored so we can clean up on reset
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ows_policy_id: Option<String>,
}

impl Default for SentinelState {
    fn default() -> Self {
        Self {
            status: AgentStatus::Uninitialized,
            bridge_mode: BridgeMode::Unknown,
            agent_wallet: None,
            recovery_wallet: None,
            policy: Policy::default(),
            simulated_balance_usd: 0.0,
            total_spent_usd: 0.0,
            last_heartbeat: None,
            lease_expires_at: None,
            freeze_reason: None,
            events: Vec::new(),
            ows_key_id: None,
            ows_policy_id: None,
        }
    }
}

// --- API Response Types ---

#[derive(Debug, Serialize)]
pub struct SetupResponse {
    pub status: AgentStatus,
    pub agent_wallet: WalletInfo,
    pub recovery_wallet: WalletInfo,
    pub policy: Policy,
    pub simulated_balance_usd: f64,
}

#[derive(Debug, Serialize)]
pub struct ActionResponse {
    pub decision: PolicyDecision,
    pub reason: String,
    pub simulated_balance_usd: f64,
    pub status: AgentStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub execution: Option<ActionExecution>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionExecution {
    pub attempted: bool,
    pub succeeded: bool,
    pub method: String,
    pub url: String,
    pub summary: String,
}

#[derive(Debug, Serialize)]
pub struct HeartbeatResponse {
    pub acknowledged: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_deadline_sec: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lease_ttl_sec: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct ResetResponse {
    pub reset: bool,
    pub status: AgentStatus,
    pub events: Vec<AuditEvent>,
}

#[derive(Debug, Serialize)]
pub struct UnfreezeResponse {
    pub status: AgentStatus,
    pub new_key_id: Option<String>,
    pub reason: String,
}

#[derive(Debug, Serialize)]
pub struct RecoveryResponse {
    pub status: AgentStatus,
    pub recovery_wallet: Option<WalletInfo>,
    pub swept: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub balance_snapshot: Option<String>,
    pub reason: String,
}

#[derive(Debug, Serialize)]
pub struct StatusResponse {
    pub status: AgentStatus,
    pub bridge_mode: BridgeMode,
    pub agent_wallet: Option<WalletInfo>,
    pub recovery_wallet: Option<WalletInfo>,
    pub policy: Policy,
    pub simulated_balance_usd: f64,
    pub total_spent_usd: f64,
    pub last_heartbeat: Option<DateTime<Utc>>,
    pub lease_expires_at: Option<DateTime<Utc>>,
    pub heartbeat_seconds_remaining: Option<i64>,
    pub lease_seconds_remaining: Option<i64>,
    pub freeze_reason: Option<String>,
    pub events: Vec<AuditEvent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ows_key_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ows_policy_id: Option<String>,
}
