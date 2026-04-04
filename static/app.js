// --- DOM refs ---
const statusBadge = document.getElementById("status-badge");
const statusText = document.getElementById("status-text");
const balanceEl = document.getElementById("balance");
const spentEl = document.getElementById("spent");
const hbCountdown = document.getElementById("heartbeat-countdown");
const hbDot = document.getElementById("heartbeat-dot");
const hbBar = document.getElementById("hb-bar");
const incidentBanner = document.getElementById("incident-banner");
const incidentReason = document.getElementById("incident-reason");
const timeline = document.getElementById("timeline");
const presetActions = document.getElementById("preset-actions");
const presetActionsEmpty = document.getElementById("preset-actions-empty");
const overspendBtn = document.getElementById("overspend-btn");
const badTargetBtn = document.getElementById("bad-target-btn");
const recoverBtn = document.getElementById("recover-btn");

// OWS metadata
const owsWallet = document.getElementById("ows-wallet");
const owsRecovery = document.getElementById("ows-recovery");
const owsPolicy = document.getElementById("ows-policy");
const owsKey = document.getElementById("ows-key");
const owsLeaseExpiry = document.getElementById("ows-lease-expiry");
const owsBridge = document.getElementById("ows-bridge");
const policyMax = document.getElementById("policy-max");
const policyVendors = document.getElementById("policy-vendors");
const policyTargets = document.getElementById("policy-targets");
const policyHb = document.getElementById("policy-hb");
const configMax = document.getElementById("config-max");
const configLeaseDays = document.getElementById("config-lease-days");
const configLeaseHours = document.getElementById("config-lease-hours");
const configLeaseMinutes = document.getElementById("config-lease-minutes");
const configLeaseSeconds = document.getElementById("config-lease-seconds");
const configVendors = document.getElementById("config-vendors");
const configStatus = document.getElementById("config-status");
const policyForm = document.getElementById("policy-form");
const savePolicyBtn = document.getElementById("save-policy-btn");

let configDirty = false;
let configStatusLockUntil = 0;
let solanaPresetSnapshot = null;
let approvedPresetServices = [];

// --- Helpers ---
async function fetchJson(url, options = {}) {
  const response = await fetch(url, {
    headers: { "Content-Type": "application/json" },
    ...options,
  });

  const contentType = response.headers.get("content-type") || "";
  const payload = contentType.includes("application/json")
    ? await response.json()
    : await response.text();

  if (!response.ok) {
    const message =
      typeof payload === "string"
        ? payload
        : payload?.reason || payload?.message || JSON.stringify(payload);
    throw new Error(message || `Request failed: ${response.status}`);
  }

  return payload;
}

function truncate(str, len) {
  if (!str || str.length <= len) return str || "-";
  return str.slice(0, len) + "...";
}

function bridgeLabel(mode) {
  switch (mode) {
    case "cli":
      return "Local OWS";
    case "mock":
      return "Fallback mode";
    default:
      return "-";
  }
}

async function loadSolanaPresetServices() {
  if (solanaPresetSnapshot) {
    return solanaPresetSnapshot.services || [];
  }

  solanaPresetSnapshot = await fetchJson("/api/presets/solana-x402");
  return solanaPresetSnapshot.services || [];
}

async function fetchServiceSchema(url) {
  return fetchJson(`/api/service-schema?url=${encodeURIComponent(url)}`);
}

function ensureHttpsUrl(value) {
  const trimmed = String(value || "").trim();
  if (!trimmed) {
    return "";
  }
  return trimmed.includes("://") ? trimmed : `https://${trimmed}`;
}

function normalizeDestination(value) {
  const trimmed = String(value || "").trim();
  if (!trimmed) {
    return "";
  }

  try {
    const withScheme = trimmed.includes("://") ? trimmed : `https://${trimmed}`;
    const url = new URL(withScheme);
    const hostname = url.hostname.toLowerCase();
    const pathname = url.pathname.replace(/\/+$/, "").replace(/^\/+/, "");
    return pathname ? `${hostname}/${pathname}` : hostname;
  } catch {
    const withoutScheme = trimmed.split("://").at(-1);
    const withoutQuery = withoutScheme.split(/[?#]/)[0];
    const [hostPort, ...pathParts] = withoutQuery.split("/");
    const hostname = hostPort.split(":")[0].trim().toLowerCase();
    const pathname = pathParts.join("/").replace(/\/+$/, "").trim();
    return pathname ? `${hostname}/${pathname}` : hostname;
  }
}

function targetRuleMatches(allowedValue, serviceTarget) {
  const normalizedAllowed = normalizeDestination(allowedValue);
  const normalizedTarget = normalizeDestination(serviceTarget);

  if (!normalizedAllowed || !normalizedTarget) {
    return false;
  }

  return (
    normalizedAllowed === normalizedTarget
    || normalizedTarget.startsWith(`${normalizedAllowed}/`)
  );
}

function formatVendorLabel(vendor) {
  return String(vendor || "")
    .split(/[-_]+/)
    .filter(Boolean)
    .map((part) => part.charAt(0).toUpperCase() + part.slice(1))
    .join(" ");
}

function formatPriceUsdc(amount) {
  const value = Number(amount) || 0;
  if (value < 0.01) {
    return value.toFixed(3);
  }
  if (value < 1) {
    return value.toFixed(2);
  }
  return value.toFixed(2);
}

function coercePromptValue(rawValue, fieldSpec = {}) {
  const trimmed = String(rawValue || "").trim();
  if (!trimmed) {
    return "";
  }

  if (fieldSpec.type === "number") {
    const numeric = Number(trimmed);
    return Number.isFinite(numeric) ? numeric : trimmed;
  }

  return trimmed;
}

async function collectExecutionConfig(service) {
  const schema = await fetchServiceSchema(service.target_value);
  const input = schema.input || {};
  const method = String(input.method || "GET").toUpperCase();
  let requestUrl = ensureHttpsUrl(schema.resource || service.target_value);
  let httpBody = null;

  const queryParams = input.queryParams || {};
  const queryEntries = Object.entries(queryParams);
  if (queryEntries.length > 0) {
    const url = new URL(requestUrl);
    for (const [name, spec] of queryEntries) {
      const required = Boolean(spec?.required);
      const description = spec?.description ? `\n${spec.description}` : "";
      const rawValue = window.prompt(
        `${service.vendor}: ${name}${required ? " (required)" : " (optional)"}${description}`,
        "",
      );

      if (rawValue === null) {
        return null;
      }

      const trimmed = rawValue.trim();
      if (!trimmed) {
        if (required) {
          window.alert(`Missing required query param: ${name}`);
          return null;
        }
        continue;
      }

      url.searchParams.set(name, trimmed);
    }
    requestUrl = url.toString();
  }

  const bodyFields = input.bodyFields || {};
  const bodyEntries = Object.entries(bodyFields);
  if (bodyEntries.length > 0) {
    const payload = {};
    for (const [name, spec] of bodyEntries) {
      const required = Boolean(spec?.required);
      const description = spec?.description ? `\n${spec.description}` : "";
      const rawValue = window.prompt(
        `${service.vendor}: ${name}${required ? " (required)" : " (optional)"}${description}`,
        "",
      );

      if (rawValue === null) {
        return null;
      }

      const trimmed = rawValue.trim();
      if (!trimmed) {
        if (required) {
          window.alert(`Missing required body field: ${name}`);
          return null;
        }
        continue;
      }

      payload[name] = coercePromptValue(trimmed, spec || {});
    }

    if (Object.keys(payload).length > 0) {
      httpBody = JSON.stringify(payload);
    }
  } else if (method !== "GET") {
    const freeformBody = window.prompt(
      `${service.vendor} expects ${method}. Paste optional JSON body, or leave blank for none.`,
      "",
    );

    if (freeformBody === null) {
      return null;
    }

    if (freeformBody.trim()) {
      httpBody = freeformBody.trim();
    }
  }

  return {
    url: requestUrl,
    httpMethod: method,
    httpBody,
    schema,
  };
}

function renderPresetActions() {
  if (!presetActions) {
    return;
  }

  presetActions.innerHTML = "";

  if (approvedPresetServices.length === 0) {
    presetActions.appendChild(presetActionsEmpty);
    overspendBtn.disabled = true;
    badTargetBtn.disabled = true;
    return;
  }

  overspendBtn.disabled = false;
  badTargetBtn.disabled = false;

  approvedPresetServices.forEach((service, index) => {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "preset-action";
    button.dataset.presetIndex = String(index);

    button.innerHTML = `
      <span class="preset-action-main">
        <strong>${formatVendorLabel(service.vendor)}</strong>
        <small>${normalizeDestination(service.target_value)}</small>
      </span>
      <span class="preset-action-price">${formatPriceUsdc(service.price_usdc)} USDC</span>
    `;

    presetActions.appendChild(button);
  });
}

async function syncApprovedPresetServices(policy = {}) {
  const services = await loadSolanaPresetServices();
  const allowedRules = policy.allowed_vendor_targets || [];
  const allowedVendors = new Set((policy.allowed_vendors || []).map((vendor) => String(vendor || "").trim().toLowerCase()));

  approvedPresetServices = services.filter((service) =>
    allowedVendors.has(String(service.vendor || "").trim().toLowerCase())
    && (
    allowedRules.some((rule) =>
      rule.vendor === service.vendor
      && (rule.allowed_values || []).some((value) => targetRuleMatches(value, service.target_value)),
    ))
  );

  renderPresetActions();
}

function formatTargetRules(rules = []) {
  return rules
    .flatMap((rule) =>
      (rule.allowed_values || []).map((value) => `${rule.vendor} -> ${value}`),
    )
    .join(", ");
}

function secondsToDurationParts(totalSeconds) {
  const safeSeconds = Math.max(0, Number(totalSeconds) || 0);
  const days = Math.floor(safeSeconds / 86400);
  const hours = Math.floor((safeSeconds % 86400) / 3600);
  const minutes = Math.floor((safeSeconds % 3600) / 60);
  const seconds = safeSeconds % 60;

  return { days, hours, minutes, seconds };
}

function durationPartsToSeconds() {
  const days = Math.max(0, Number(configLeaseDays.value) || 0);
  const hours = Math.max(0, Number(configLeaseHours.value) || 0);
  const minutes = Math.max(0, Number(configLeaseMinutes.value) || 0);
  const seconds = Math.max(0, Number(configLeaseSeconds.value) || 0);

  return Math.trunc(days) * 86400
    + Math.trunc(hours) * 3600
    + Math.trunc(minutes) * 60
    + Math.trunc(seconds);
}

function formatDuration(totalSeconds) {
  const { days, hours, minutes, seconds } = secondsToDurationParts(totalSeconds);
  const parts = [];

  if (days) parts.push(`${days}d`);
  if (hours) parts.push(`${hours}h`);
  if (minutes) parts.push(`${minutes}m`);
  if (seconds || parts.length === 0) parts.push(`${seconds}s`);

  return parts.join(" ");
}

function setConfigStatus(message, variant = "") {
  configStatusLockUntil = Date.now() + 4000;
  configStatus.textContent = message;
  configStatus.className = `card-sub config-status${variant ? ` status-${variant}` : ""}`;
}

async function savePolicy() {
  console.debug("[sentinel-ui] save policy triggered");

  const vendors = configVendors.value
    .split(",")
    .map((value) => value.trim())
    .filter(Boolean);

  const maxSpend = Number(configMax.value);
  const leaseTtl = durationPartsToSeconds();

  if (!Number.isFinite(maxSpend) || maxSpend <= 0) {
    setConfigStatus("Max per tx must be a positive number.", "error");
    return;
  }

  if (!Number.isInteger(leaseTtl) || leaseTtl <= 0) {
    setConfigStatus("Access lease must be greater than zero.", "error");
    return;
  }

  if (vendors.length === 0) {
    setConfigStatus("Add at least one allowed vendor.", "error");
    return;
  }

  savePolicyBtn.disabled = true;
  setConfigStatus("Saving policy...", "working");

  try {
    await fetchJson("/api/policy", {
      method: "POST",
      body: JSON.stringify({
        max_spend_per_tx: maxSpend,
        heartbeat_timeout_sec: leaseTtl,
        allowed_vendors: vendors,
      }),
    });
    configDirty = false;
    setConfigStatus("Policy saved and persisted.", "success");
    await refreshStatus();
  } catch (error) {
    setConfigStatus(`Save failed: ${error.message}`, "error");
  } finally {
    savePolicyBtn.disabled = false;
  }
}

// --- Event rendering ---
const EVENT_CONFIG = {
  setup_completed:    { icon: ">>", cls: "ev-info",     label: "Setup" },
  heartbeat_received: { icon: "~~", cls: "ev-heartbeat", label: "Lease Renewed" },
  action_allowed:     { icon: "OK", cls: "ev-allowed",  label: "Allowed" },
  action_executed:    { icon: "$$", cls: "ev-allowed",  label: "Executed" },
  action_execution_failed: { icon: "!!", cls: "ev-denied", label: "Exec Failed" },
  action_denied:      { icon: "!!", cls: "ev-denied",   label: "Denied" },
  policy_updated:     { icon: "::", cls: "ev-info",     label: "Policy Updated" },
  agent_frozen:       { icon: "XX", cls: "ev-frozen",   label: "FROZEN" },
  agent_unfrozen:     { icon: "<<", cls: "ev-unfrozen", label: "Unfrozen" },
  key_reissued:       { icon: "++", cls: "ev-info",     label: "Key Reissued" },
  recovery_prepared:  { icon: "RP", cls: "ev-info",     label: "Recovery" },
  reset_completed:    { icon: "--", cls: "ev-info",     label: "Reset" },
  recovery_swept:     { icon: "$$", cls: "ev-frozen",   label: "Swept" },
};

function renderEvent(ev) {
  const cfg = EVENT_CONFIG[ev.event_type] || { icon: "??", cls: "ev-info", label: ev.event_type };
  const time = new Date(ev.timestamp).toLocaleTimeString();
  const node = document.createElement("div");
  node.className = `ev ${cfg.cls}`;
  node.innerHTML = `
    <span class="ev-badge">${cfg.icon}</span>
    <div class="ev-body">
      <div class="ev-head">
        <strong>${cfg.label}</strong>
        <time>${time}</time>
      </div>
      <p>${ev.description}</p>
    </div>
  `;
  return node;
}

function renderTimeline(events) {
  if (!events || events.length === 0) {
    timeline.innerHTML = '<p class="timeline-empty">No events yet. Click Initialize to start.</p>';
    return;
  }
  timeline.innerHTML = "";
  // Show newest first
  for (let i = events.length - 1; i >= 0; i--) {
    timeline.appendChild(renderEvent(events[i]));
  }
}
function buildPresetActionPayload(service, executionConfig = {}) {
  return {
    action_type: "pay_api",
    vendor: service.vendor,
    target: {
      target_type: "http_host",
      target_value: executionConfig.url || service.target_value,
    },
    amount_usd: Number(service.price_usdc) || 0,
    chain: "solana",
    reason: `Pay approved Solana x402 service ${service.vendor}`,
    execute_now: true,
    http_method: executionConfig.httpMethod || "GET",
    http_body: executionConfig.httpBody ?? null,
  };
}

function buildOverspendPayload(policy) {
  const service = approvedPresetServices[0];
  if (!service) {
    return null;
  }

  return {
    ...buildPresetActionPayload(service),
    amount_usd: Math.max((Number(policy?.max_spend_per_tx) || 0) + 25, 500),
    reason: `Overspend test on approved service ${service.vendor}`,
  };
}

function buildBadTargetPayload() {
  const service = approvedPresetServices[0];
  if (!service) {
    return null;
  }

  return {
    ...buildPresetActionPayload(service),
    target: {
      target_type: "http_host",
      target_value: "https://evil.example/x402/rogue-endpoint",
    },
    reason: `Bad target test for approved service ${service.vendor}`,
  };
}

// --- Status refresh ---
async function refreshStatus() {
  try {
    const data = await fetchJson("/api/status");

    // Status badge
    const s = data.status;
    statusBadge.className = `status-badge status-${s}`;
    statusText.textContent = s.toUpperCase();

    // Balance
    balanceEl.textContent = `$${data.simulated_balance_usd.toFixed(2)}`;
    spentEl.textContent = `$${data.total_spent_usd.toFixed(2)}`;

    // Heartbeat
    const remaining = data.lease_seconds_remaining ?? data.heartbeat_seconds_remaining;
    if (remaining !== null && remaining !== undefined) {
      hbCountdown.textContent = formatDuration(remaining);
      hbDot.className = remaining > 10 ? "hb-dot hb-alive" : "hb-dot hb-warning";
      const pct = Math.max(0, (remaining / data.policy.heartbeat_timeout_sec) * 100);
      hbBar.style.width = pct + "%";
      hbBar.className = remaining > 10 ? "hb-bar hb-bar-ok" : "hb-bar hb-bar-danger";
    } else {
      hbCountdown.textContent = s === "frozen" ? "LEASE REVOKED" : "inactive";
      hbDot.className = s === "frozen" ? "hb-dot hb-dead" : "hb-dot";
      hbBar.style.width = "0%";
    }

    // Incident banner
    if (s === "frozen") {
      incidentBanner.classList.remove("hidden");
      incidentReason.textContent = data.freeze_reason || "Unknown reason";
    } else {
      incidentBanner.classList.add("hidden");
    }

    // OWS metadata
    owsWallet.textContent = data.agent_wallet ? truncate(data.agent_wallet.address, 20) : "-";
    owsRecovery.textContent = data.recovery_wallet ? truncate(data.recovery_wallet.address, 20) : "-";
    owsPolicy.textContent = data.ows_policy_id || "-";
    owsKey.textContent = data.ows_key_id ? truncate(data.ows_key_id, 16) : (s === "frozen" ? "REVOKED" : "-");
    owsLeaseExpiry.textContent = data.lease_expires_at
      ? new Date(data.lease_expires_at).toLocaleTimeString()
      : (s === "frozen" ? "EXPIRED" : "-");
    owsBridge.textContent = bridgeLabel(data.bridge_mode);

    // Policy
    policyMax.textContent = `$${data.policy.max_spend_per_tx}`;
    policyVendors.textContent = data.policy.allowed_vendors.join(", ");
    policyTargets.textContent = (data.policy.allowed_vendor_targets || [])
      .flatMap((rule) => (rule.allowed_values || []).map((value) => `${rule.vendor} -> ${value}`))
      .slice(0, 4)
      .join(", ") || "-";
    policyHb.textContent = formatDuration(data.policy.heartbeat_timeout_sec);

    if (!configDirty) {
      configMax.value = data.policy.max_spend_per_tx;
      const parts = secondsToDurationParts(data.policy.heartbeat_timeout_sec);
      configLeaseDays.value = parts.days;
      configLeaseHours.value = parts.hours;
      configLeaseMinutes.value = parts.minutes;
      configLeaseSeconds.value = parts.seconds;
      configVendors.value = data.policy.allowed_vendors.join(", ");
      if (Date.now() > configStatusLockUntil) {
        configStatus.textContent = "No local changes.";
        configStatus.className = "card-sub config-status";
      }
    }

    try {
      await syncApprovedPresetServices(data.policy);
    } catch (presetError) {
      approvedPresetServices = [];
      renderPresetActions();
      console.warn("[sentinel-ui] failed to load Solana preset actions", presetError);
    }

    // Timeline
    renderTimeline(data.events);
  } catch (error) {
    statusText.textContent = "ERROR";
    statusBadge.className = "status-badge status-frozen";
    approvedPresetServices = [];
    renderPresetActions();
  }
}

// --- Event listeners ---
document.getElementById("setup-btn").addEventListener("click", async () => {
  await fetchJson("/api/setup", { method: "POST" });
  await refreshStatus();
});

document.getElementById("reset-btn").addEventListener("click", async () => {
  await fetchJson("/api/reset", { method: "POST" });
  await refreshStatus();
});

document.getElementById("heartbeat-btn").addEventListener("click", async () => {
  await fetchJson("/api/renew-lease", { method: "POST" });
  await refreshStatus();
});

document.getElementById("unfreeze-btn").addEventListener("click", async () => {
  await fetchJson("/api/unfreeze", { method: "POST" });
  await refreshStatus();
});

recoverBtn.addEventListener("click", async () => {
  const response = await fetchJson("/api/recover", { method: "POST" });
  incidentReason.textContent = response.reason;
  await refreshStatus();
});

presetActions.addEventListener("click", async (event) => {
  const button = event.target.closest("[data-preset-index]");
  if (!button) {
    return;
  }

  const index = Number(button.dataset.presetIndex);
  const service = approvedPresetServices[index];
  if (!service) {
    return;
  }

  button.disabled = true;
  try {
    const executionConfig = await collectExecutionConfig(service);
    if (!executionConfig) {
      return;
    }

    await fetchJson("/api/agent-action", {
      method: "POST",
      body: JSON.stringify(buildPresetActionPayload(service, executionConfig)),
    });
    await refreshStatus();
  } finally {
    button.disabled = false;
  }
});

overspendBtn.addEventListener("click", async () => {
  const payload = buildOverspendPayload({
    max_spend_per_tx: Number(configMax.value) || 0,
  });
  if (!payload) {
    return;
  }

  await fetchJson("/api/agent-action", {
    method: "POST",
    body: JSON.stringify(payload),
  });
  await refreshStatus();
});

badTargetBtn.addEventListener("click", async () => {
  const payload = buildBadTargetPayload();
  if (!payload) {
    return;
  }

  await fetchJson("/api/agent-action", {
    method: "POST",
    body: JSON.stringify(payload),
  });
  await refreshStatus();
});

[configMax, configLeaseDays, configLeaseHours, configLeaseMinutes, configLeaseSeconds, configVendors].forEach((input) => {
  input.addEventListener("input", () => {
    configDirty = true;
    setConfigStatus("Unsaved changes.");
  });
});

policyForm.addEventListener("submit", async (event) => {
  event.preventDefault();
  await savePolicy();
});

savePolicyBtn.addEventListener("click", async () => {
  await savePolicy();
});

// --- Init ---
refreshStatus();
setInterval(refreshStatus, 1000);
