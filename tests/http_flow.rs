use std::{path::PathBuf, sync::Arc};

use agent_sentinel::{
    build_app,
    state::AppState,
    types::{AgentStatus, SentinelState},
};
use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
};
use serde_json::{json, Value};
use tokio::sync::RwLock;
use tower::util::ServiceExt;
use uuid::Uuid;

struct TestEnv {
    state_path: PathBuf,
}

impl TestEnv {
    fn new() -> Self {
        let state_path = std::env::temp_dir().join(format!("agent-sentinel-it-{}.json", Uuid::new_v4()));
        std::env::set_var("SENTINEL_FORCE_MOCK", "1");
        std::env::set_var("SENTINEL_STATE_PATH", &state_path);
        Self { state_path }
    }
}

impl Drop for TestEnv {
    fn drop(&mut self) {
        std::env::remove_var("SENTINEL_FORCE_MOCK");
        std::env::remove_var("SENTINEL_STATE_PATH");
        let _ = std::fs::remove_file(&self.state_path);
    }
}

fn test_app() -> axum::Router {
    let state: AppState = Arc::new(RwLock::new(SentinelState::default()));
    build_app(state)
}

async fn json_response(response: axum::response::Response) -> Value {
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn integration_http_flow_covers_setup_policy_actions_and_recovery() {
    let _env = TestEnv::new();
    let app = test_app();

    let setup = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/setup")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(setup.status(), StatusCode::OK);
    let setup_json = json_response(setup).await;
    assert_eq!(setup_json["status"], "active");
    assert_eq!(setup_json["simulated_balance_usd"], 100.0);

    let service_schema = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/service-schema?url=https%3A%2F%2Fblocksearch.dev%2Fapi%2Fentity%2Fsearch")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(service_schema.status(), StatusCode::OK);
    let service_schema_json = json_response(service_schema).await;
    assert_eq!(service_schema_json["input"]["method"], "GET");
    assert_eq!(service_schema_json["input"]["queryParams"]["query"]["required"], true);

    let base_demo_preset = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/presets/base-x402-demo")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(base_demo_preset.status(), StatusCode::OK);
    let base_demo_json = json_response(base_demo_preset).await;
    assert_eq!(base_demo_json["services"][0]["network"], "base");

    let policy_update = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/policy")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "max_spend_per_tx": 40,
                        "heartbeat_timeout_sec": 3661,
                        "allowed_vendors": ["openai", "allium"],
                        "allowed_vendor_targets": [
                            {
                                "vendor": "openai",
                                "target_type": "http_host",
                                "allowed_values": ["https://api.openai.com/v1"]
                            },
                            {
                                "vendor": "allium",
                                "target_type": "http_host",
                                "allowed_values": ["api.allium.so"]
                            }
                        ]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(policy_update.status(), StatusCode::OK);
    let policy_json = json_response(policy_update).await;
    assert_eq!(policy_json["policy"]["heartbeat_timeout_sec"], 3661);
    assert_eq!(policy_json["policy"]["max_spend_per_tx"], 40.0);

    let allowed_action = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/agent-action")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "action_type": "pay_api",
                        "vendor": "openai",
                        "target": {
                            "target_type": "http_host",
                            "target_value": "https://api.openai.com/v1/chat/completions"
                        },
                        "amount_usd": 5,
                        "chain": "solana",
                        "reason": "safe action",
                        "execute_now": true,
                        "http_method": "GET"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(allowed_action.status(), StatusCode::OK);
    let allowed_json = json_response(allowed_action).await;
    assert_eq!(allowed_json["decision"], "allowed");
    assert_eq!(allowed_json["status"], "active");
    assert_eq!(allowed_json["execution"]["attempted"], true);
    assert_eq!(allowed_json["execution"]["succeeded"], true);

    let bad_target_action = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/agent-action")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "action_type": "pay_api",
                        "vendor": "openai",
                        "target": {
                            "target_type": "http_host",
                            "target_value": "https://evil.example/phish"
                        },
                        "amount_usd": 5,
                        "chain": "solana",
                        "reason": "bad target"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_target_action.status(), StatusCode::OK);
    let bad_target_json = json_response(bad_target_action).await;
    assert_eq!(bad_target_json["decision"], "frozen");
    assert_eq!(bad_target_json["status"], "frozen");

    let recover = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/recover")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(recover.status(), StatusCode::OK);
    let recover_json = json_response(recover).await;
    assert_eq!(recover_json["status"], "frozen");
    assert_eq!(recover_json["swept"], false);
    assert!(recover_json["balance_snapshot"].is_string());

    let unfreeze = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/unfreeze")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unfreeze.status(), StatusCode::OK);
    let unfreeze_json = json_response(unfreeze).await;
    assert_eq!(unfreeze_json["status"], "active");
    assert!(unfreeze_json["new_key_id"].is_string());

    let renew = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/renew-lease")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(renew.status(), StatusCode::OK);
    let renew_json = json_response(renew).await;
    assert_eq!(renew_json["acknowledged"], true);
    assert_eq!(renew_json["lease_ttl_sec"], 3661);

    let status = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/status")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(status.status(), StatusCode::OK);
    let status_json = json_response(status).await;
    assert_eq!(status_json["status"], "active");
    assert_eq!(status_json["policy"]["heartbeat_timeout_sec"], 3661);
    assert_eq!(status_json["policy"]["allowed_vendor_targets"][0]["vendor"], "openai");

    let recovered_state: SentinelState = agent_sentinel::storage::load_state()
        .unwrap()
        .expect("persisted state should exist after integration flow");
    assert_eq!(recovered_state.status, AgentStatus::Active);
    assert_eq!(recovered_state.policy.heartbeat_timeout_sec, 3661);
    assert_eq!(recovered_state.policy.max_spend_per_tx, 40.0);

    let reset = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/reset")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(reset.status(), StatusCode::OK);
    let reset_json = json_response(reset).await;
    assert_eq!(reset_json["status"], "uninitialized");
}
