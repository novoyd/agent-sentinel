# Agent Integration Guide

This is the **practical contract** for wiring an AI agent into Agent Sentinel.

Use this document if you want another agent runtime to:

- initialize Sentinel
- load or rely on an operator-approved Solana x402 service
- renew its access lease
- submit actions for approval
- handle freeze events
- resume after operator unfreeze

This guide is intentionally **framework-agnostic**. It applies whether the agent is:

- a shell script
- a Python loop
- a Node service
- a Claude/Codex/OpenAI tool-calling harness

## Mental Model

Sentinel is a **localhost sidecar** that sits between the agent and wallet access.

- OWS handles wallet, policy, and key primitives
- Sentinel handles runtime trust over time
- the agent talks to Sentinel over HTTP
- Sentinel decides whether to allow, deny, freeze, revoke, or reissue access

The trust loop is:

1. Operator initializes Sentinel
2. Sentinel issues a scoped OWS key
3. Agent renews its lease periodically
4. Agent submits actions through Sentinel
5. Sentinel freezes access on anomaly or lease expiry
6. Operator unfreezes and Sentinel issues a fresh key

## Minimum Integration Surface

An agent only needs three routes for the core loop:

1. `POST /api/renew-lease`
2. `POST /api/agent-action`
3. `GET /api/status`

Operator flows use:

1. `POST /api/setup`
2. `POST /api/policy`
3. `POST /api/recover`
4. `POST /api/unfreeze`
5. `POST /api/reset`

Optional helper route for richer x402 integrations:

1. `GET /api/service-schema`

## Base URL

Default local sidecar address:

```text
http://127.0.0.1:3000
```

## Agent Startup Sequence

### 1. Ensure Sentinel is initialized

Operator or setup script:

```bash
curl -X POST http://127.0.0.1:3000/api/setup
```

### 2. Ensure at least one approved destination exists

For the current Solana-first demo flow, the easiest path is:

1. open `/targets.html`
2. click `Import Solana x402 Preset`
3. save the imported destinations

That gives the agent a real service registry to work against instead of ad-hoc vendor strings.

### 3. Start lease renewal

Agent should renew before expiry.

Recommended cadence:

- renew every `10s` for short demo TTLs
- in a longer-lived deployment, renew well before half the TTL is consumed

Example:

```bash
curl -X POST http://127.0.0.1:3000/api/renew-lease
```

Successful response:

```json
{
  "acknowledged": true,
  "next_deadline_sec": 30,
  "lease_ttl_sec": 30
}
```

If renewal fails, the agent should stop trying to spend and switch into a blocked state.

### 4. Submit actions through Sentinel

The cleanest flow now is:

- agent chooses a service that is already approved in policy
- agent optionally inspects the x402 request schema for that service
- agent sends the vendor id plus the concrete destination URL
- Sentinel verifies both before allowing the action

For local testing, the example client in `examples/agent-client.sh` auto-selects the first approved Solana x402 service by intersecting:

- `GET /api/presets/solana-x402`
- `GET /api/status`
- `GET /api/service-schema`

That extra schema step matters because the approved Solana services are not all identical:

- some are plain `GET`
- some need required query params
- some need `POST` JSON bodies

Example allowed action:

```json
{
  "action_type": "pay_api",
  "vendor": "blocksearch-entity-search",
  "target": {
    "target_type": "http_host",
    "target_value": "https://blocksearch.dev/api/entity/search"
  },
  "amount_usd": 0.01,
  "chain": "solana",
  "reason": "Query an approved Solana x402 service",
  "execute_now": true,
  "http_method": "GET"
}
```

POST it to:

```bash
curl -X POST http://127.0.0.1:3000/api/agent-action \
  -H 'Content-Type: application/json' \
  -d '{ ... }'
```

Successful response:

```json
{
  "decision": "allowed",
  "reason": "Action approved: $0.01 to blocksearch-entity-search via blocksearch.dev/api/entity/search on solana.",
  "simulated_balance_usd": 99.99,
  "status": "active"
}
```

Frozen response:

```json
{
  "decision": "frozen",
  "reason": "Target 'evil.example/x402/rogue-endpoint' is not an approved destination for vendor 'blocksearch-entity-search'. Allowed targets: [\"blocksearch.dev/api/entity/search\"]. Agent frozen.",
  "simulated_balance_usd": 99.99,
  "status": "frozen"
}
```

## Action Contract

### Required fields

- `action_type`
- `vendor`
- `target.target_type`
- `target.target_value`
- `amount_usd`
- `chain`
- `reason`

### Useful execution fields

- `execute_now`
- `http_method`
- `http_body`

### Dynamic x402 service discovery

Sentinel can inspect a known approved service before execution:

```bash
curl "http://127.0.0.1:3000/api/service-schema?url=https%3A%2F%2Fblocksearch.dev%2Fapi%2Fentity%2Fsearch"
```

The response includes the discovered request shape, for example:

- `GET` plus required query params
- or `POST` plus published JSON body fields

Current examples we verified:

- `blocksearch.dev/api/entity/search`
  - `GET`
  - required query param: `query`
- `blocksearch.dev/api/transfers`
  - `GET`
  - optional filter params
- `emc2ai.io/x402/einstein/report`
  - `POST`
  - JSON body with required `prompt`
- `dev-api2.xhashtag.io/.../twitter-reach`
  - `POST`
  - discoverable, but body fields are not fully published

### Supported `action_type`

- `pay_api`
- `send_funds`
- `swap_tokens`
- `buy_service`

### Current target model

Today the easiest path is:

- service name
- concrete destination URL

Internally Sentinel normalizes URLs to `host/path`, so these map to the same destination:

- `blocksearch.dev/api/entity/search`
- `https://blocksearch.dev/api/entity/search`
- `https://blocksearch.dev/api/entity/search?limit=10`

Services on the same host can still coexist if their paths differ:

- `blocksearch.dev/api/transfers`
- `blocksearch.dev/api/entity/search`
- `blocksearch.dev/api/entity/flow`

## Agent Behavior On Each Outcome

### If `decision == "allowed"`

- continue work
- optionally log the approval reason

### If `decision == "denied"`

- do not retry immediately
- surface the reason to the operator or agent supervisor
- treat as a policy miss, not an incident

### If `decision == "frozen"`

- stop all spend attempts immediately
- stop trusting the current access lease
- wait for operator action
- poll `GET /api/status` or wait for an out-of-band signal

### If lease renewal is rejected

Treat it like a freeze:

- stop making action requests
- enter blocked mode
- wait for `POST /api/unfreeze` by the operator

## Recovery Inspection

`POST /api/recover` is the current recovery endpoint.

Today it does two real things:

- queries OWS for the frozen wallet's live balance snapshot
- records a recovery-prepared event in the audit trail

Today it does **not** yet perform a full onchain sweep automatically. That still requires chain-specific transfer construction.

## Operator Policy Updates

The operator controls:

- `max_spend_per_tx`
- `heartbeat_timeout_sec`
- `allowed_vendors`
- `allowed_vendor_targets`

The easiest UI for destinations is the dedicated targets page:

```text
/targets.html
```

The easiest operator bootstrap is:

1. import the `Solana x402 preset`
2. prune or edit the destinations you actually want
3. save the approved set

Agents only care about the resulting contract:

- trusted service name
- approved destination URL/host

If you want the current live snapshot that backs the preset, see:

- `docs/solana-x402-services.md`
- `data/solana-x402-services.json`

## Status Route

Use `GET /api/status` for:

- current agent status
- active/frozen state
- lease countdown
- current policy
- current OWS key id
- current policy id
- incident reason

Useful fields:

- `status`
- `lease_seconds_remaining`
- `freeze_reason`
- `policy`
- `ows_key_id`
- `ows_policy_id`

## Example Loop

Pseudo-code:

```text
start:
  while running:
    every N seconds:
      renew lease
      if renewal rejected:
        enter blocked mode

    when work requires spend:
      submit action
      if allowed:
        continue
      if denied:
        surface reason and stop that action
      if frozen:
        enter blocked mode

blocked mode:
  poll status
  if status becomes active again:
    resume normal loop
```

## Example Files In This Repo

- shell client:
  - `examples/agent-client.sh`
  - auto-selects the first currently approved Solana x402 preset service
  - inspects `/api/service-schema`
  - fills sensible defaults for common required fields like `query` and `prompt`
- core HTTP routes:
  - `src/routes.rs`
- example integration test:
  - `tests/http_flow.rs`

## Current Limits

- Sentinel is currently a **localhost sidecar**, not a remote multi-tenant service
- vendor identity is still operator-maintained, not cryptographically attested
- approved actions still sign proof messages rather than performing one real downstream API/payment action
- recovery is containment-oriented today; real fund sweep semantics are not fully implemented

## Should This Be A `SKILL.md`?

**Not first.**

The primary artifact should be a normal repo doc like this one, because:

- every agent/framework can read it
- it is not tied to a single platform
- it doubles as human onboarding

Create a `SKILL.md` **after** this if you want Codex/Claude-style agents to auto-discover and use Sentinel in a more guided way.

Best stack:

1. `docs/agent-integration.md` as the source of truth
2. `examples/agent-client.sh` as the minimal runnable example
3. optional `SKILL.md` later as an agent-specific wrapper over the same contract
