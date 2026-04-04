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
const executionModal = document.getElementById("execution-modal");
const executionTitle = document.getElementById("execution-title");
const executionSubtitle = document.getElementById("execution-subtitle");
const executionVendor = document.getElementById("execution-vendor");
const executionMethod = document.getElementById("execution-method");
const executionPrice = document.getElementById("execution-price");
const executionEndpoint = document.getElementById("execution-endpoint");
const executionEmpty = document.getElementById("execution-empty");
const executionFields = document.getElementById("execution-fields");
const executionError = document.getElementById("execution-error");
const executionForm = document.getElementById("execution-form");
const executionCloseBtn = document.getElementById("execution-close-btn");
const executionCancelBtn = document.getElementById("execution-cancel-btn");
const executionSubmitBtn = document.getElementById("execution-submit-btn");

// OWS metadata
const owsAgentSolana = document.getElementById("ows-agent-solana");
const owsAgentBase = document.getElementById("ows-agent-base");
const owsRecoverySolana = document.getElementById("ows-recovery-solana");
const owsRecoveryBase = document.getElementById("ows-recovery-base");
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
let curatedPresetSnapshots = new Map();
let approvedPresetServices = [];
let currentExecutionContext = null;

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

function walletAddressFor(wallet, chain) {
  if (!wallet) {
    return "-";
  }

  const address = wallet.addresses_by_chain?.[chain]
    || (wallet.chain === chain ? wallet.address : null)
    || null;

  return truncate(address, 20) || "-";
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

async function loadPresetServices(endpoint) {
  if (curatedPresetSnapshots.has(endpoint)) {
    const snapshot = curatedPresetSnapshots.get(endpoint);
    return (snapshot.services || []).map((service) => ({
      ...service,
      network: service.network || snapshot.network || null,
    }));
  }

  const snapshot = await fetchJson(endpoint);
  curatedPresetSnapshots.set(endpoint, snapshot);
  return (snapshot.services || []).map((service) => ({
    ...service,
    network: service.network || snapshot.network || null,
  }));
}

async function loadCuratedPresetServices() {
  const [solanaServices, baseDemoServices] = await Promise.all([
    loadPresetServices("/api/presets/solana-x402"),
    loadPresetServices("/api/presets/base-x402-demo"),
  ]);

  return [...solanaServices, ...baseDemoServices];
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

function serviceLabel(service) {
  return service.display_name || formatVendorLabel(service.vendor);
}

function formatNetworkLabel(network) {
  return String(network || "")
    .replace(/[-_]+/g, " ")
    .replace(/\b\w/g, (char) => char.toUpperCase());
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

function defaultInputValue(fieldName, fieldSpec = {}) {
  const defaults = {
    query: "solana",
    searchQuery: "solana",
    base: "solana",
    limit: "10",
    prompt: "Give me a short Solana market report.",
    roomId: "sentinel-demo",
    userId: "sentinel-agent",
  };

  if (fieldName in defaults) {
    return defaults[fieldName];
  }

  if (fieldSpec.required) {
    return "sentinel";
  }

  return "";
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

function resetExecutionModal() {
  executionFields.innerHTML = "";
  executionError.textContent = "";
  executionError.className = "config-status";
  executionEmpty.textContent = "This service does not publish any extra input fields. You can execute it directly.";
  executionEmpty.classList.add("hidden");
  currentExecutionContext = null;
}

function closeExecutionModal() {
  executionModal.classList.add("hidden");
  document.body.style.overflow = "";
  executionSubmitBtn.disabled = false;
  resetExecutionModal();
}

function renderExecutionField(sectionLabel, kind, name, spec = {}) {
  const wrapper = document.createElement("div");
  wrapper.className = "execution-field";

  const label = document.createElement("label");
  label.textContent = `${name}${spec.required ? " *" : ""}`;
  label.htmlFor = `execution-${kind}-${name}`;
  wrapper.appendChild(label);

  const input = document.createElement(kind === "raw_json" ? "textarea" : "input");
  input.id = `execution-${kind}-${name}`;
  input.dataset.section = sectionLabel;
  input.dataset.fieldKind = kind;
  input.dataset.fieldName = name;
  input.dataset.required = spec.required ? "true" : "false";
  input.dataset.valueType = spec.type || "string";
  input.placeholder = spec.description || "";

  if (kind !== "raw_json") {
    input.type = spec.type === "number" ? "number" : "text";
    if (spec.type === "number") {
      input.step = "any";
    }
  }

  input.value = defaultInputValue(name, spec);
  wrapper.appendChild(input);

  if (spec.description) {
    const helper = document.createElement("small");
    helper.textContent = spec.description;
    wrapper.appendChild(helper);
  }

  return wrapper;
}

function renderExecutionSection(title, kind, entries) {
  const section = document.createElement("div");
  section.className = "execution-section";

  const heading = document.createElement("div");
  heading.className = "execution-section-title";
  heading.textContent = title;
  section.appendChild(heading);

  entries.forEach(([name, spec]) => {
    section.appendChild(renderExecutionField(title, kind, name, spec || {}));
  });

  return section;
}

function renderAdvancedJsonSection() {
  const details = document.createElement("details");
  details.className = "execution-advanced";

  const summary = document.createElement("summary");
  summary.textContent = "Advanced JSON body (optional)";
  details.appendChild(summary);

  const note = document.createElement("p");
  note.className = "execution-advanced-note";
  note.textContent = "Only use this if the service requires a custom POST payload. Most services should be tried directly first.";
  details.appendChild(note);

  details.appendChild(
    renderExecutionSection("JSON Body", "raw_json", [
      [
        "json_body",
        {
          description: "Paste a valid JSON object if you need to override the default request body.",
        },
      ],
    ]),
  );

  return details;
}

function openExecutionModal(service, schema) {
  resetExecutionModal();

  const input = schema.input || {};
  const method = String(input.method || "GET").toUpperCase();
  const resource = ensureHttpsUrl(schema.resource || service.target_value);
  const queryEntries = Object.entries(input.queryParams || {});
  const bodyEntries = Object.entries(input.bodyFields || {});
  const needsRawJson = method !== "GET" && bodyEntries.length === 0;

  currentExecutionContext = {
    service,
    schema,
    resource,
    method,
  };

  executionTitle.textContent = `Execute ${serviceLabel(service)}`;
  executionSubtitle.textContent = service.notes || schema.description || "Review the request shape and execute the approved service.";
  executionVendor.textContent = serviceLabel(service);
  executionMethod.textContent = method;
  executionPrice.textContent = `${formatPriceUsdc(service.price_usdc)} USDC`;
  executionEndpoint.textContent = normalizeDestination(resource);

  if (queryEntries.length > 0) {
    executionFields.appendChild(renderExecutionSection("Query Params", "query", queryEntries));
  }

  if (bodyEntries.length > 0) {
    executionFields.appendChild(renderExecutionSection("JSON Body", "body", bodyEntries));
  } else if (needsRawJson) {
    executionEmpty.textContent = "This service does not publish a request schema. Try executing it directly first, or expand the advanced body section if you need to send custom JSON.";
    executionFields.appendChild(renderAdvancedJsonSection());
  }

  if (queryEntries.length === 0 && bodyEntries.length === 0 && !needsRawJson) {
    executionEmpty.classList.remove("hidden");
  } else if (needsRawJson) {
    executionEmpty.classList.remove("hidden");
  }

  executionModal.classList.remove("hidden");
  document.body.style.overflow = "hidden";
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
        <strong>${serviceLabel(service)}</strong>
        <small>${normalizeDestination(service.target_value)}${service.network ? ` · ${formatNetworkLabel(service.network)}` : ""}</small>
      </span>
      <span class="preset-action-price">${formatPriceUsdc(service.price_usdc)} USDC</span>
    `;

    presetActions.appendChild(button);
  });
}

async function syncApprovedPresetServices(policy = {}) {
  const services = await loadCuratedPresetServices();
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
    chain: service.network || "solana",
    reason: `Pay approved x402 service ${service.vendor}`,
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

function gatherExecutionConfigFromModal() {
  if (!currentExecutionContext) {
    return null;
  }

  const url = new URL(currentExecutionContext.resource);
  const bodyPayload = {};
  let rawJsonBody = "";

  executionError.textContent = "";
  executionError.className = "config-status";

  const fields = executionFields.querySelectorAll("[data-field-name]");
  for (const field of fields) {
    const value = field.value.trim();
    const required = field.dataset.required === "true";
    const fieldKind = field.dataset.fieldKind;
    const fieldName = field.dataset.fieldName;

    if (!value) {
      if (required) {
        executionError.textContent = `${fieldName} is required.`;
        executionError.className = "config-status status-error";
        field.focus();
        return null;
      }
      continue;
    }

    if (fieldKind === "query") {
      url.searchParams.set(fieldName, value);
      continue;
    }

    if (fieldKind === "body") {
      bodyPayload[fieldName] = coercePromptValue(value, { type: field.dataset.valueType });
      continue;
    }

    if (fieldKind === "raw_json") {
      rawJsonBody = value;
    }
  }

  let httpBody = null;
  if (Object.keys(bodyPayload).length > 0) {
    httpBody = JSON.stringify(bodyPayload);
  } else if (rawJsonBody) {
    try {
      httpBody = JSON.stringify(JSON.parse(rawJsonBody));
    } catch {
      executionError.textContent = "Raw JSON body must be valid JSON.";
      executionError.className = "config-status status-error";
      return null;
    }
  }

  return {
    url: url.toString(),
    httpMethod: currentExecutionContext.method,
    httpBody,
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
    owsAgentSolana.textContent = walletAddressFor(data.agent_wallet, "solana");
    owsAgentBase.textContent = walletAddressFor(data.agent_wallet, "base");
    owsRecoverySolana.textContent = walletAddressFor(data.recovery_wallet, "solana");
    owsRecoveryBase.textContent = walletAddressFor(data.recovery_wallet, "base");
    owsPolicy.textContent = data.ows_policy_id || "-";
    owsKey.textContent = data.ows_key_id ? truncate(data.ows_key_id, 16) : (s === "frozen" ? "REVOKED" : "-");
    owsLeaseExpiry.textContent = data.lease_expires_at
      ? new Date(data.lease_expires_at).toLocaleTimeString()
      : (s === "frozen" ? "EXPIRED" : "-");
    owsBridge.textContent = bridgeLabel(data.bridge_mode);

    // Policy
    policyMax.textContent = `$${data.policy.max_spend_per_tx}`;
    policyVendors.textContent = data.policy.allowed_vendors.join(", ") || "-";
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

executionCloseBtn.addEventListener("click", closeExecutionModal);
executionCancelBtn.addEventListener("click", closeExecutionModal);
executionModal.addEventListener("click", (event) => {
  if (event.target === executionModal) {
    closeExecutionModal();
  }
});

document.addEventListener("keydown", (event) => {
  if (event.key === "Escape" && !executionModal.classList.contains("hidden")) {
    closeExecutionModal();
  }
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
    const schema = await fetchServiceSchema(service.target_value);
    openExecutionModal(service, schema);
  } finally {
    button.disabled = false;
  }
});

executionForm.addEventListener("submit", async (event) => {
  event.preventDefault();

  if (!currentExecutionContext) {
    return;
  }

  const executionConfig = gatherExecutionConfigFromModal();
  if (!executionConfig) {
    return;
  }

  executionSubmitBtn.disabled = true;
  executionError.textContent = "Executing service...";
  executionError.className = "config-status status-working";

  try {
    await fetchJson("/api/agent-action", {
      method: "POST",
      body: JSON.stringify(buildPresetActionPayload(currentExecutionContext.service, executionConfig)),
    });
    closeExecutionModal();
    await refreshStatus();
  } catch (error) {
    executionError.textContent = `Execution failed: ${error.message}`;
    executionError.className = "config-status status-error";
  } finally {
    executionSubmitBtn.disabled = false;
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
