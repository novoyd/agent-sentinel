const statusEl = document.getElementById("status");
const balanceEl = document.getElementById("balance");
const spentEl = document.getElementById("spent");
const heartbeatEl = document.getElementById("heartbeat");
const freezeReasonEl = document.getElementById("freeze-reason");
const eventsEl = document.getElementById("events");

async function fetchJson(url, options = {}) {
  const response = await fetch(url, {
    headers: { "Content-Type": "application/json" },
    ...options,
  });

  if (!response.ok) {
    throw new Error(`Request failed: ${response.status}`);
  }

  return response.json();
}

async function refreshStatus() {
  try {
    const data = await fetchJson("/api/status");
    statusEl.textContent = data.status;
    balanceEl.textContent = `$${data.simulated_balance_usd.toFixed(2)}`;
    spentEl.textContent = `$${data.total_spent_usd.toFixed(2)}`;
    heartbeatEl.textContent =
      data.heartbeat_seconds_remaining ?? "inactive";
    freezeReasonEl.textContent = data.freeze_reason ?? "No freeze reason.";
    eventsEl.textContent = JSON.stringify(data.events, null, 2);
  } catch (error) {
    eventsEl.textContent = `Failed to fetch status: ${error.message}`;
  }
}

function actionPayload(kind) {
  switch (kind) {
    case "overspend":
      return {
        action_type: "pay_api",
        vendor: "openai",
        amount_usd: 500,
        chain: "solana",
        reason: "Intentional overspend test",
      };
    case "vendor":
      return {
        action_type: "pay_api",
        vendor: "unknown_vendor",
        amount_usd: 5,
        chain: "solana",
        reason: "Intentional allowlist test",
      };
    default:
      return {
        action_type: "pay_api",
        vendor: "openai",
        amount_usd: 5,
        chain: "solana",
        reason: "Safe spend test",
      };
  }
}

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

document.querySelectorAll("[data-action]").forEach((button) => {
  button.addEventListener("click", async () => {
    await fetchJson("/api/agent-action", {
      method: "POST",
      body: JSON.stringify(actionPayload(button.dataset.action)),
    });
    await refreshStatus();
  });
});

refreshStatus();
setInterval(refreshStatus, 1000);
