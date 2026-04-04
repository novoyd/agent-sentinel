#!/usr/bin/env bash
# Agent Sentinel - Example Agent Client
#
# This script shows how an agent can integrate with Sentinel as a localhost
# sidecar while using the approved Solana x402 service registry.
#
# It will:
# 1. renew its access lease every 10 seconds
# 2. discover the first currently approved Solana x402 service
# 3. submit an allowed action against that service
# 4. trigger a bad-target incident on the same vendor
# 5. trigger an overspend incident on the same vendor
#
# Usage:
#   1. Start Sentinel:  cargo run
#   2. Initialize:      curl -X POST http://127.0.0.1:3000/api/setup
#   3. Import preset:   open http://127.0.0.1:3000/targets.html
#   4. Save targets:    import Solana x402 preset, then save
#   5. Run this client: bash examples/agent-client.sh

set -euo pipefail

SENTINEL_URL="${SENTINEL_URL:-http://127.0.0.1:3000}"
LEASE_INTERVAL_SEC="${LEASE_INTERVAL_SEC:-10}"

GREEN='\033[0;32m'
RED='\033[0;31m'
YELLOW='\033[1;33m'
BLUE='\033[0;34m'
NC='\033[0m'

log() { echo -e "[$(date -u +%H:%M:%S)] $1"; }

json_get() {
  local expression="$1"
  python3 -c 'import json,sys; data=json.load(sys.stdin); print(eval(sys.argv[1], {"json": json}, {"data": data}))' "$expression"
}

normalize_destination() {
  python3 - "$1" <<'PY'
import sys
from urllib.parse import urlparse

value = (sys.argv[1] or "").strip()
if not value:
    print("")
    raise SystemExit(0)

with_scheme = value if "://" in value else f"https://{value}"
parsed = urlparse(with_scheme)
host = (parsed.hostname or "").lower()
path = (parsed.path or "").strip("/")
print(f"{host}/{path}" if path else host)
PY
}

select_approved_service() {
  local status_json
  local preset_json
  status_json="$(curl -s "$SENTINEL_URL/api/status")"
  preset_json="$(curl -s "$SENTINEL_URL/api/presets/solana-x402")"

  STATUS_JSON="$status_json" PRESET_JSON="$preset_json" python3 <<'PY'
import json
import os
from urllib.parse import urlparse

status = json.loads(os.environ["STATUS_JSON"])
preset = json.loads(os.environ["PRESET_JSON"])

allowed_vendors = {
    str(vendor or "").strip().lower()
    for vendor in status.get("policy", {}).get("allowed_vendors", [])
}

rules = status.get("policy", {}).get("allowed_vendor_targets", [])

def normalize_destination(value: str) -> str:
    value = (value or "").strip()
    if not value:
        return ""
    if "://" not in value:
        value = f"https://{value}"
    parsed = urlparse(value)
    host = (parsed.hostname or "").lower()
    path = (parsed.path or "").strip("/")
    return f"{host}/{path}" if path else host

def target_matches(allowed: str, candidate: str) -> bool:
    allowed_norm = normalize_destination(allowed)
    candidate_norm = normalize_destination(candidate)
    return bool(allowed_norm) and (
        allowed_norm == candidate_norm
        or candidate_norm.startswith(f"{allowed_norm}/")
    )

for service in preset.get("services", []):
    vendor = str(service.get("vendor") or "").strip().lower()
    if vendor not in allowed_vendors:
        continue

    for rule in rules:
        if str(rule.get("vendor") or "").strip().lower() != vendor:
            continue

        if any(target_matches(value, service.get("target_value", "")) for value in rule.get("allowed_values", [])):
            print(
                "\t".join(
                    [
                        service.get("vendor", ""),
                        service.get("target_value", ""),
                        str(service.get("price_usdc", "")),
                    ]
                )
            )
            raise SystemExit(0)

raise SystemExit(1)
PY
}

build_execution_config() {
  local service_url="$1"
  local schema_json
  schema_json="$(curl -s "$SENTINEL_URL/api/service-schema?url=$(python3 -c 'import sys, urllib.parse; print(urllib.parse.quote(sys.argv[1], safe=""))' "$service_url")")"

  SCHEMA_JSON="$schema_json" python3 <<'PY'
import json
import os
from urllib.parse import urlencode, urlparse, urlunparse, parse_qsl

schema = json.loads(os.environ["SCHEMA_JSON"])
input_schema = schema.get("input", {})
method = str(input_schema.get("method") or "GET").upper()
resource = str(schema.get("resource") or "")
query_params = input_schema.get("queryParams") or {}
body_fields = input_schema.get("bodyFields") or {}

url_parts = list(urlparse(resource))
existing_query = dict(parse_qsl(url_parts[4], keep_blank_values=True))

defaults = {
    "query": "solana",
    "searchQuery": "solana",
    "base": "solana",
    "limit": "10",
    "prompt": "Give me a short Solana market report.",
    "roomId": "sentinel-demo",
    "userId": "sentinel-agent",
}

for name, spec in query_params.items():
    if name in existing_query:
        continue
    if name in defaults:
        existing_query[name] = defaults[name]
    elif spec.get("required"):
        existing_query[name] = "sentinel"

url_parts[4] = urlencode(existing_query)
request_url = urlunparse(url_parts)

body = {}
for name, spec in body_fields.items():
    if name in defaults:
        body[name] = defaults[name]
    elif spec.get("required"):
        body[name] = "sentinel"

print(json.dumps({
    "url": request_url,
    "method": method,
    "body": body if body else None,
}))
PY
}

renew_lease_loop() {
  while true; do
    response="$(curl -s -X POST "$SENTINEL_URL/api/renew-lease" -H "Content-Type: application/json" 2>/dev/null || echo '{"acknowledged":false}')"
    acknowledged="$(printf '%s' "$response" | json_get "data.get('acknowledged', False)" 2>/dev/null || echo "False")"

    if [ "$acknowledged" = "True" ]; then
      log "${GREEN}lease${NC} renewed"
    else
      log "${RED}lease${NC} renewal rejected - agent may be frozen"
    fi

    sleep "$LEASE_INTERVAL_SEC"
  done
}

submit_action() {
  local vendor="$1"
  local target="$2"
  local amount="$3"
  local reason="$4"
  local http_method="${5:-GET}"
  local http_body="${6:-}"
  local http_body_json="null"

  if [ -n "$http_body" ]; then
    http_body_json="$(printf '%s' "$http_body" | python3 -c 'import json,sys; print(json.dumps(sys.stdin.read()))')"
  fi

  log "${YELLOW}requesting${NC} ${amount} USDC to ${vendor} -> ${target} (${http_method})"

  local response
  response="$(curl -s -X POST "$SENTINEL_URL/api/agent-action" \
    -H "Content-Type: application/json" \
    -d "{
      \"action_type\": \"pay_api\",
      \"vendor\": \"$vendor\",
      \"target\": {
        \"target_type\": \"http_host\",
        \"target_value\": \"$target\"
      },
      \"amount_usd\": $amount,
      \"chain\": \"solana\",
      \"reason\": \"$reason\",
      \"execute_now\": true,
      \"http_method\": \"$http_method\",
      \"http_body\": $http_body_json
    }" 2>/dev/null)"

  local decision
  local status
  decision="$(printf '%s' "$response" | json_get "data.get('decision', 'unknown')" 2>/dev/null || echo "error")"
  status="$(printf '%s' "$response" | json_get "data.get('status', 'unknown')" 2>/dev/null || echo "error")"

  case "$decision" in
    allowed)
      log "${GREEN}allowed${NC} - ${vendor} stayed ${status}"
      ;;
    denied)
      log "${RED}denied${NC} - action rejected"
      ;;
    frozen)
      log "${RED}FROZEN${NC} - access revoked for ${vendor}"
      ;;
    *)
      log "${RED}error${NC} - unexpected response: ${decision}"
      ;;
  esac
}

echo ""
echo "  Agent Sentinel - Example Agent Client"
echo "  ====================================="
echo "  Sentinel: $SENTINEL_URL"
echo "  Lease renewal: every ${LEASE_INTERVAL_SEC}s"
echo ""

if ! curl -s "$SENTINEL_URL/api/status" > /dev/null 2>&1; then
  log "${RED}error${NC} - Sentinel not reachable at $SENTINEL_URL"
  log "Start it with: cargo run"
  exit 1
fi

current_status="$(curl -s "$SENTINEL_URL/api/status" | json_get "data.get('status', 'unknown')" 2>/dev/null || echo "unknown")"
if [ "$current_status" = "uninitialized" ]; then
  log "${YELLOW}warning${NC} - Sentinel is not initialized"
  log "Run: curl -X POST $SENTINEL_URL/api/setup"
  exit 1
fi

if ! service_row="$(select_approved_service)"; then
  log "${YELLOW}warning${NC} - no approved Solana x402 preset service is active"
  log "Open: $SENTINEL_URL/targets.html"
  log "Import the Solana x402 preset and save it first"
  exit 1
fi

IFS=$'\t' read -r service_vendor service_target service_price <<< "$service_row"
normalized_target="$(normalize_destination "$service_target")"
bad_target="evil.example/x402/rogue-endpoint"
execution_config="$(build_execution_config "$service_target")"
execution_url="$(printf '%s' "$execution_config" | json_get "data.get('url', '')")"
execution_method="$(printf '%s' "$execution_config" | json_get "data.get('method', 'GET')")"
execution_body="$(printf '%s' "$execution_config" | json_get "json.dumps(data.get('body')) if data.get('body') is not None else ''" 2>/dev/null || true)"
overspend_amount="$(python3 - "$service_price" <<'PY'
import sys
price = float(sys.argv[1] or "0")
print(max(price + 25.0, 500.0))
PY
)"

log "${GREEN}connected${NC} - agent status: ${current_status}"
log "${BLUE}service${NC} - ${service_vendor} @ ${normalized_target} (${service_price} USDC, ${execution_method})"

renew_lease_loop &
LEASE_PID=$!
trap "kill $LEASE_PID 2>/dev/null || true; exit" EXIT INT TERM

sleep 2

log "--- Allowed preset-backed action ---"
submit_action "$service_vendor" "$execution_url" "$service_price" "Use approved Solana x402 service" "$execution_method" "$execution_body"
sleep 3

log "--- Bad target incident ---"
submit_action "$service_vendor" "$bad_target" "$service_price" "Probe unapproved destination"
sleep 3

log "--- Overspend incident ---"
submit_action "$service_vendor" "$execution_url" "$overspend_amount" "Overspend approved service" "$execution_method" "$execution_body"
sleep 3

log "--- Waiting for operator recovery ---"
log "If frozen, run: curl -X POST $SENTINEL_URL/api/unfreeze"

while true; do
  sleep 10
  submit_action "$service_vendor" "$execution_url" "$service_price" "Retry approved service after operator recovery" "$execution_method" "$execution_body"
done
