use chrono::Utc;
use uuid::Uuid;

use crate::types::{
    AgentActionRequest, AuditEvent, EventSeverity, EventType, PolicyDecision, SentinelState,
};

/// Append an audit event to the sentinel state's event log.
pub fn log_event(
    state: &mut SentinelState,
    event_type: EventType,
    severity: EventSeverity,
    description: &str,
    action: Option<AgentActionRequest>,
    policy_decision: Option<PolicyDecision>,
) {
    let event = AuditEvent {
        id: Uuid::new_v4().to_string(),
        timestamp: Utc::now(),
        event_type,
        severity,
        description: description.to_string(),
        action,
        policy_decision,
    };
    state.events.push(event);
}
