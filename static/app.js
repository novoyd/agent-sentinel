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

// OWS metadata
const owsWallet = document.getElementById("ows-wallet");
const owsRecovery = document.getElementById("ows-recovery");
const owsPolicy = document.getElementById("ows-policy");
const owsKey = document.getElementById("ows-key");
const owsBridge = document.getElementById("ows-bridge");
const policyMax = document.getElementById("policy-max");
const policyVendors = document.getElementById("policy-vendors");
const policyHb = document.getElementById("policy-hb");

// --- Helpers ---
async function fetchJson(url, options = {}) {
  const response = await fetch(url, {
    headers: { "Content-Type": "application/json" },
    ...options,
  });
  if (!response.ok) throw new Error(`Request failed: ${response.status}`);
  return response.json();
}

function truncate(str, len) {
  if (!str || str.length <= len) return str || "-";
  return str.slice(0, len) + "...";
}

function bridgeLabel(mode) {
  switch (mode) {
    case "cli":
      return "OWS CLI (real)";
    case "mock":
      return "Mock bridge";
    default:
      return "-";
  }
}

// --- Event rendering ---
const EVENT_CONFIG = {
  setup_completed:    { icon: ">>", cls: "ev-info",     label: "Setup" },
  heartbeat_received: { icon: "~~", cls: "ev-heartbeat", label: "Lease Renewed" },
  action_allowed:     { icon: "OK", cls: "ev-allowed",  label: "Allowed" },
  action_denied:      { icon: "!!", cls: "ev-denied",   label: "Denied" },
  agent_frozen:       { icon: "XX", cls: "ev-frozen",   label: "FROZEN" },
  agent_unfrozen:     { icon: "<<", cls: "ev-unfrozen", label: "Unfrozen" },
  key_reissued:       { icon: "++", cls: "ev-info",     label: "Key Reissued" },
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
      hbCountdown.textContent = `${remaining}s`;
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
    owsBridge.textContent = bridgeLabel(data.bridge_mode);

    // Policy
    policyMax.textContent = `$${data.policy.max_spend_per_tx}`;
    policyVendors.textContent = data.policy.allowed_vendors.join(", ");
    policyHb.textContent = `${data.policy.heartbeat_timeout_sec}s`;

    // Timeline
    renderTimeline(data.events);
  } catch (error) {
    statusText.textContent = "ERROR";
    statusBadge.className = "status-badge status-frozen";
  }
}

// --- Action payloads ---
function actionPayload(kind) {
  switch (kind) {
    case "overspend":
      return { action_type: "pay_api", vendor: "openai", amount_usd: 500, chain: "solana", reason: "Bulk inference job" };
    case "vendor":
      return { action_type: "pay_api", vendor: "unknown_vendor", amount_usd: 5, chain: "solana", reason: "Unknown vendor test" };
    default:
      return { action_type: "pay_api", vendor: "openai", amount_usd: 5, chain: "solana", reason: "Summarize research paper" };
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
  await fetchJson("/api/heartbeat", { method: "POST" });
  await refreshStatus();
});

document.getElementById("unfreeze-btn").addEventListener("click", async () => {
  await fetchJson("/api/unfreeze", { method: "POST" });
  await refreshStatus();
});

document.querySelectorAll("[data-action]").forEach((button) => {
  button.addEventListener("click", async () => {
    await fetchJson("/api/agent-action", {
      method: "POST",
      body: JSON.stringify(actionPayload(button.dataset.action)),
    });
    await refreshStatus();
  });
});

// --- Init ---
refreshStatus();
setInterval(refreshStatus, 1000);
