# Agent Sentinel

**A runtime failsafe for OWS-powered agent wallets.**

Most OWS hackathon projects help agents do more. Agent Sentinel focuses on the opposite problem: **how to safely stop an autonomous wallet when the agent goes silent, behaves abnormally, or loses operator trust**.

Agent Sentinel sits between an AI agent and its wallet access. OWS policy handles transaction-level rules; Sentinel handles runtime trust over time by treating agent access like a renewable lease. The agent has to keep checking in, or its OWS key gets revoked. Renewal is not just a timer bump: Sentinel rotates the underlying OWS API key with a fresh expiry window.

Built for the **OWS Hackathon**, targeting **Track 02: Agent Spend Governance & Identity**.

## Why This Is Different

This is **not**:

- another natural-language wallet assistant
- another transaction risk scorer
- another observability dashboard for generic signing events

This **is**:

- a **runtime watchdog**
- a **dead man's switch**
- a **circuit breaker for agent wallet access**

The core question is not just, "Is this transaction safe?"

The core question is: **"Is this agent still safe to trust with wallet access at all?"**

## What It Does

- Enforces policy-gated wallet actions
- Freezes the agent on overspend attempts
- Freezes the agent on unknown vendors
- Treats wallet access like a renewable lease that must be renewed by agent check-ins
- Detects missing lease renewals and trips a dead man's switch
- Revokes the live OWS API key when the agent is frozen
- Reissues a fresh OWS API key when the operator restores trust
- Rotates the live OWS API key when the access lease is renewed
- Persists runtime state and operator policy config to disk, then recovers it on boot
- Lets operators tune max/tx, lease ttl, and vendor allowlist from the dashboard
- Lets operators configure the access lease with days / hours / minutes / seconds instead of raw seconds
- Verifies that each action names both a trusted vendor and an approved concrete target
- Includes a dedicated `Targets` page for bulk-managing service names + destination URLs without editing low-level rule syntax
- Prevents duplicate service names and duplicate destination URLs in the approved-destinations registry
- Discovers x402 request schemas live so approved services can ask for required query params or POST bodies
- Executes approved `pay_api` actions through real `ows pay request`
- Supports frozen-state recovery inspection through real `ows fund balance`
- Shows operators the full audit trail in a live dashboard
- Ships with an example client another team can integrate against quickly

## Current Architecture

- **Backend:** Rust + Axum
- **Frontend:** single static HTML/CSS/JS dashboard
- **State:** `Arc<RwLock<...>>` with local JSON persistence + recovery on boot
- **OWS integration:** trait-based bridge
  - `CliBridge` (real OWS CLI) used when `ows` is installed
  - `MockBridge` fallback when CLI is not available

The current MVP is intentionally **Solana-first**:

- setup uses `"solana"` as the default chain
- the mock bridge emits Solana-style base58-looking addresses
- simulator actions currently target `"solana"`

## Core Policy Rules

The main demo intentionally keeps policy simple:

1. `max_spend_per_tx`
2. `allowed_vendors`
3. `allowed_vendor_targets`
4. `heartbeat_timeout_sec` (lease TTL and key expiry window)

Current defaults:

- max spend per tx: `$25`
- allowed vendors: `openai`, `allium`, `firecrawl`
- verified targets:
  - `openai -> http_host -> api.openai.com`
  - `allium -> http_host -> api.allium.so`
  - `firecrawl -> http_host -> api.firecrawl.dev`
- lease TTL: `30s`

## Demo Flow

1. Initialize the system
2. Agent wallet and recovery wallet are created
3. Trigger `Safe Spend` twice
4. Trigger `Overspend`
5. Agent freezes immediately and the audit log records why
6. Operator clicks `Unfreeze + Reissue Key`
7. Agent resumes with a fresh OWS key
8. Renew the lease and watch Sentinel rotate the OWS key
9. Stop renewing the lease
10. Wait for the lease TTL to expire
11. Dead man's switch freezes the agent again and logs the incident

## Manual Verification

Every part of the main MVP flow has been manually validated:

- `Setup`: active state, `$100` simulated balance, wallets created
- `Safe Spend x2`: allowed, balance decrements to `$95` and `$90`
- `Overspend ($500)`: frozen, freeze reason set
- `Unknown Vendor`: frozen, vendor not in allowlist
- `Bad Target`: frozen, known vendor attempted to hit an unapproved host
- `Unfreeze`: active again with a fresh OWS key
- `Reset`: back to uninitialized state, OWS resources cleaned up
- `Lease renewal`: acknowledged, fresh key issued with a new `30s` ttl
- `Dead man's switch`: auto-freeze after ~`32s` of silence

## Run Locally

From the project root:

```bash
cargo run
```

Or with a custom port:

```bash
PORT=4000 cargo run
```

Or with a custom persistence path:

```bash
SENTINEL_STATE_PATH=/tmp/sentinel-state.json cargo run
```

The server binds to:

- `http://127.0.0.1:3000`

Useful endpoints:

- dashboard: `http://127.0.0.1:3000`
- targets registry: `http://127.0.0.1:3000/targets.html`
- status: `http://127.0.0.1:3000/api/status`
- example agent: `bash examples/agent-client.sh`
- agent integration guide: `docs/agent-integration.md`
- Solana x402 snapshot: `docs/solana-x402-services.md`

For a quick compile check:

```bash
cargo check
```

For backend tests:

```bash
cargo test
```

Current automated coverage includes:

- unit tests for policy normalization / allow-deny logic / lease expiry
- unit tests for duplicate destination validation
- an HTTP integration test covering setup, service-schema lookup, policy update, allowed action, bad-target freeze, recovery inspection, unfreeze, lease renewal, reset, and persisted-state recovery

## API

### `POST /api/setup`

Initializes:

- agent wallet
- recovery wallet
- default policy
- simulated balance
- first audit event

```bash
curl -X POST http://127.0.0.1:3000/api/setup
```

### `GET /api/status`

Returns current:

- status
- wallets
- policy
- balance
- total spent
- lease countdown
- freeze reason
- audit events

```bash
curl http://127.0.0.1:3000/api/status
```

### `GET /api/service-schema`

Inspects an x402-enabled service and returns the discovered request shape Sentinel should use.

```bash
curl "http://127.0.0.1:3000/api/service-schema?url=https%3A%2F%2Fblocksearch.dev%2Fapi%2Fentity%2Fsearch"
```

This is what lets Sentinel support mixed Solana services such as:

- `GET` endpoints with required query params
- `POST` endpoints with published JSON body fields

### `POST /api/agent-action`

Safe example:

```bash
curl -X POST http://127.0.0.1:3000/api/agent-action \
  -H 'Content-Type: application/json' \
  -d '{
    "action_type": "pay_api",
    "vendor": "openai",
    "target": {
      "target_type": "http_host",
      "target_value": "api.openai.com"
    },
    "amount_usd": 5.0,
    "chain": "solana",
    "reason": "Safe spend test",
    "execute_now": true,
    "http_method": "GET"
  }'
```

Overspend example:

```bash
curl -X POST http://127.0.0.1:3000/api/agent-action \
  -H 'Content-Type: application/json' \
  -d '{
    "action_type": "pay_api",
    "vendor": "openai",
    "target": {
      "target_type": "http_host",
      "target_value": "api.openai.com"
    },
    "amount_usd": 500.0,
    "chain": "solana",
    "reason": "Intentional overspend test"
  }'
```

Bad target example:

```bash
curl -X POST http://127.0.0.1:3000/api/agent-action \
  -H 'Content-Type: application/json' \
  -d '{
    "action_type": "pay_api",
    "vendor": "openai",
    "target": {
      "target_type": "http_host",
      "target_value": "evil.example"
    },
    "amount_usd": 5.0,
    "chain": "solana",
    "reason": "Intentional target mismatch"
  }'
```

### `POST /api/heartbeat`

Legacy-compatible heartbeat endpoint. Equivalent to renewing the access lease.

```bash
curl -X POST http://127.0.0.1:3000/api/heartbeat
```

### `POST /api/renew-lease`

Preferred endpoint name for the sidecar model. Renews the agent's access lease by rotating a fresh OWS API key with a new expiry window.

```bash
curl -X POST http://127.0.0.1:3000/api/renew-lease
```

### `POST /api/reset`

```bash
curl -X POST http://127.0.0.1:3000/api/reset
```

### `POST /api/policy`

Update operator-controlled policy knobs and persist them locally.

```bash
curl -X POST http://127.0.0.1:3000/api/policy \
  -H 'Content-Type: application/json' \
  -d '{
    "max_spend_per_tx": 50,
    "heartbeat_timeout_sec": 60,
    "allowed_vendors": ["openai", "allium", "firecrawl"],
    "allowed_vendor_targets": [
      {
        "vendor": "openai",
        "target_type": "http_host",
        "allowed_values": ["api.openai.com"]
      },
      {
        "vendor": "allium",
        "target_type": "http_host",
        "allowed_values": ["api.allium.so"]
      }
    ]
  }'
```

### `POST /api/unfreeze`

```bash
curl -X POST http://127.0.0.1:3000/api/unfreeze
```

### `POST /api/recover`

Inspect the frozen wallet's live balance inventory before doing a manual or chain-specific sweep.

```bash
curl -X POST http://127.0.0.1:3000/api/recover
```

## Example Client

There is a tiny sidecar-style client example at:

- `examples/agent-client.sh`

It demonstrates the product shape this project is aiming for:

- an agent renews its access lease every `10s`
- the agent discovers the first approved Solana x402 service
- the agent requests wallet actions through Sentinel
- each action names a vendor plus a concrete verified target URL
- the agent uses `GET /api/service-schema` to fill sensible defaults for common query/body fields
- a freeze revokes the live OWS key
- each successful lease renewal rotates the live OWS key ID
- the agent stays blocked until the operator calls `POST /api/unfreeze`

## OWS Integration

The system uses a trait-based adapter (`OwsBridge`) so the Sentinel engine is independent of the wallet integration method.

On startup, the server tries `CliBridge` first (shells out to the real `ows` CLI). If the CLI is not installed, it falls back to `MockBridge` with plausible simulated data.

The design boundary is:

- **OWS policy** decides whether a specific signing request is allowed
- **Sentinel** decides whether the agent should still have any wallet access at all
- **Lease renewal** is the trust signal that rotates a fresh expiring key and keeps access alive

What is real when `ows` CLI is available:
- wallet creation (`ows wallet create`)
- message signing proof (`ows sign message`)
- x402 service execution (`ows pay request`)
- balance inspection for recovery (`ows fund balance`)
- policy registration (`ows policy create`)
- API key creation, expiry, and revocation (`ows key create --expires-at`, `ows key revoke`)
- wallet and policy cleanup on reset (`ows wallet delete`, `ows policy delete`)
- fresh key reissue on unfreeze
- fresh expiring key rotation on lease renewal

What is simulated regardless:
- agent reasoning / decision-making
- USD balances
- on-chain token transfers
- recovery sweep semantics

## Known Limitations

- balances are simulated USD values, not on-chain funds
- approved actions sign proof messages instead of broadcasting real transactions
- the current build is optimized for a single-agent demo flow
- money values use `f64`, which is acceptable for the hackathon demo but not for production accounting
- the server still falls back to `MockBridge` on machines without local OWS CLI access
- vendor identity is currently operator-maintained through vendor+target rules; a stronger production version would add signed service identity, domain proofs, or a managed registry
- Sentinel currently binds to localhost and trusts local callers. A production remote deployment should require agents to authenticate each request with their active OWS credential or an equivalent API-layer auth scheme.

## Repo Notes

- the crate and repo remain named `agent-sentinel`
- the external framing for submission/demo can emphasize it as a **runtime failsafe** or **PulseLock-style** control layer without changing the codebase name
