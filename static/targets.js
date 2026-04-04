const targetsRows = document.getElementById("targets-rows");
const targetsVendorCount = document.getElementById("targets-vendor-count");
const targetsDestinationCount = document.getElementById("targets-destination-count");
const targetsLeaseTtl = document.getElementById("targets-lease-ttl");
const targetsMaxTx = document.getElementById("targets-max-tx");
const targetsStatus = document.getElementById("targets-status");
const bulkInput = document.getElementById("bulk-input");
const bulkImportBtn = document.getElementById("bulk-import-btn");
const importSolanaPresetBtn = document.getElementById("import-solana-preset-btn");
const importBaseDemoBtn = document.getElementById("import-base-demo-btn");
const addRowBtn = document.getElementById("add-row-btn");
const saveTargetsBtn = document.getElementById("save-targets-btn");

let currentPolicy = null;
let localRows = [];

function formatDuration(totalSeconds) {
  const safeSeconds = Math.max(0, Number(totalSeconds) || 0);
  const days = Math.floor(safeSeconds / 86400);
  const hours = Math.floor((safeSeconds % 86400) / 3600);
  const minutes = Math.floor((safeSeconds % 3600) / 60);
  const seconds = safeSeconds % 60;
  const parts = [];

  if (days) parts.push(`${days}d`);
  if (hours) parts.push(`${hours}h`);
  if (minutes) parts.push(`${minutes}m`);
  if (seconds || parts.length === 0) parts.push(`${seconds}s`);

  return parts.join(" ");
}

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

async function fetchSolanaPreset() {
  const payload = await fetchJson("/api/presets/solana-x402");
  return (payload.services || []).map((service) => ({
    vendor: service.vendor,
    target_value: service.target_value,
  }));
}

async function fetchBaseDemoPreset() {
  const payload = await fetchJson("/api/presets/base-x402-demo");
  return (payload.services || []).map((service) => ({
    vendor: service.vendor,
    target_value: service.target_value,
  }));
}

function setStatus(message, variant = "") {
  targetsStatus.textContent = message;
  targetsStatus.className = `card-sub config-status${variant ? ` status-${variant}` : ""}`;
}

function normalizeDestination(value) {
  const trimmed = value.trim();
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

function findDuplicateRule(rows) {
  const seenVendors = new Map();
  const seenDestinations = new Map();

  for (const row of rows) {
    const vendor = row.vendor.trim().toLowerCase();
    const destination = normalizeDestination(row.target_value);

    if (!vendor || !destination) {
      continue;
    }

    if (seenVendors.has(vendor)) {
      return {
        type: "vendor",
        value: vendor,
      };
    }

    if (seenDestinations.has(destination)) {
      return {
        type: "destination",
        value: destination,
      };
    }

    seenVendors.set(vendor, true);
    seenDestinations.set(destination, true);
  }

  return null;
}

function expandRules(rules = []) {
  return rules.flatMap((rule) =>
    (rule.allowed_values || []).map((value) => ({
      vendor: rule.vendor || "",
      target_value: value || "",
    })),
  );
}

function groupRows(rows) {
  const grouped = new Map();

  for (const row of rows) {
    const vendor = row.vendor.trim().toLowerCase();
    const targetValue = normalizeDestination(row.target_value);

    if (!vendor || !targetValue) {
      continue;
    }

    const key = `${vendor}|http_host`;
    const entry = grouped.get(key) || {
      vendor,
      target_type: "http_host",
      allowed_values: [],
    };

    if (!entry.allowed_values.includes(targetValue)) {
      entry.allowed_values.push(targetValue);
    }

    grouped.set(key, entry);
  }

  return Array.from(grouped.values());
}

function syncRowInputs() {
  localRows = Array.from(targetsRows.querySelectorAll("tr")).map((row) => ({
    vendor: row.querySelector('[data-field="vendor"]').value,
    target_value: row.querySelector('[data-field="target_value"]').value,
  }));
}

function updateSummary() {
  const filledRows = localRows.filter((row) => row.vendor.trim() && row.target_value.trim());
  const vendors = new Set(filledRows.map((row) => row.vendor.trim().toLowerCase()));

  targetsVendorCount.textContent = String(vendors.size);
  targetsDestinationCount.textContent = String(filledRows.length);

  if (currentPolicy) {
    targetsLeaseTtl.textContent = formatDuration(currentPolicy.heartbeat_timeout_sec);
    targetsMaxTx.textContent = `$${currentPolicy.max_spend_per_tx}`;
  }
}

function createTypeOptions(selected) {
  return selected;
}

function renderRows() {
  targetsRows.innerHTML = "";

  if (localRows.length === 0) {
    localRows.push({ vendor: "", target_value: "" });
  }

  localRows.forEach((row, index) => {
    const tr = document.createElement("tr");
    tr.innerHTML = `
      <td><input data-field="vendor" type="text" value="${row.vendor}" placeholder="my-service" /></td>
      <td><input data-field="target_value" type="text" value="${row.target_value}" placeholder="https://example.com/api" /></td>
      <td><button class="ghost target-remove-btn" data-index="${index}" type="button">Remove</button></td>
    `;
    targetsRows.appendChild(tr);
  });

  targetsRows.querySelectorAll("input").forEach((input) => {
    input.addEventListener("input", () => {
      syncRowInputs();
      updateSummary();
      setStatus("Unsaved destination changes.");
    });
  });

  targetsRows.querySelectorAll(".target-remove-btn").forEach((button) => {
    button.addEventListener("click", () => {
      localRows.splice(Number(button.dataset.index), 1);
      renderRows();
      syncRowInputs();
      updateSummary();
      setStatus("Unsaved destination changes.");
    });
  });

  syncRowInputs();
  updateSummary();
}

function addRow(row = { vendor: "", target_value: "" }) {
  localRows.push(row);
  renderRows();
  setStatus("Unsaved destination changes.");
}

function parseBulkLine(line) {
  const [vendor, ...rest] = line.split(",").map((part) => part.trim());
  return {
    vendor,
    target_value: rest.join(",").trim(),
  };
}

function importRules(imported, successMessage) {
  const invalid = imported.find(
    (row) =>
      !row.vendor ||
      !row.target_value,
  );

  if (invalid) {
    setStatus("Each import line must be name,url.", "error");
    return;
  }

  const duplicate = findDuplicateRule(localRows.concat(imported));
  if (duplicate) {
    setStatus(
      duplicate.type === "vendor"
        ? `Duplicate service name: ${duplicate.value}`
        : `Duplicate destination URL: ${duplicate.value}`,
      "error",
    );
    return;
  }

  localRows = localRows.concat(imported);
  renderRows();
  setStatus(successMessage ?? `Imported ${imported.length} destination rule(s).`, "success");
}

function importBulkRules() {
  const lines = bulkInput.value
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean);

  if (lines.length === 0) {
    setStatus("Paste at least one destination rule to import.", "error");
    return;
  }

  const imported = lines.map(parseBulkLine);
  importRules(imported, `Imported ${imported.length} destination rule(s).`);
  bulkInput.value = "";
}

async function importSolanaPreset() {
  importSolanaPresetBtn.disabled = true;
  setStatus("Loading Solana x402 preset...", "working");

  try {
    const preset = await fetchSolanaPreset();
    importRules(
      preset,
      `Imported ${preset.length} live Solana x402 service(s).`,
    );
  } catch (error) {
    setStatus(`Failed to load Solana preset: ${error.message}`, "error");
  } finally {
    importSolanaPresetBtn.disabled = false;
  }
}

async function importBaseDemoPreset() {
  importBaseDemoBtn.disabled = true;
  setStatus("Loading live Base demo service...", "working");

  try {
    const preset = await fetchBaseDemoPreset();
    importRules(
      preset,
      `Imported ${preset.length} live Base demo service.`,
    );
  } catch (error) {
    setStatus(`Failed to load Base demo: ${error.message}`, "error");
  } finally {
    importBaseDemoBtn.disabled = false;
  }
}

async function saveTargets() {
  syncRowInputs();

  const cleanedRows = localRows.filter((row) => row.vendor.trim() || row.target_value.trim());
  if (cleanedRows.length === 0) {
    setStatus("Add at least one destination rule before saving.", "error");
    return;
  }

  const invalid = cleanedRows.find(
    (row) =>
      !row.vendor.trim() ||
      !row.target_value.trim(),
  );

  if (invalid) {
    setStatus("Each row needs a service name and a destination URL.", "error");
    return;
  }

  const duplicate = findDuplicateRule(cleanedRows);
  if (duplicate) {
    setStatus(
      duplicate.type === "vendor"
        ? `Duplicate service name: ${duplicate.value}`
        : `Duplicate destination URL: ${duplicate.value}`,
      "error",
    );
    return;
  }

  const allowedVendors = Array.from(
    new Set(cleanedRows.map((row) => row.vendor.trim().toLowerCase())),
  );
  const allowedVendorTargets = groupRows(
    cleanedRows.map((row) => ({
      vendor: row.vendor.trim().toLowerCase(),
      target_value: normalizeDestination(row.target_value),
    })),
  );

  saveTargetsBtn.disabled = true;
  setStatus("Saving destinations...", "working");

  try {
    const data = await fetchJson("/api/policy", {
      method: "POST",
      body: JSON.stringify({
        allowed_vendors: allowedVendors,
        allowed_vendor_targets: allowedVendorTargets,
      }),
    });

    currentPolicy = data.policy;
    localRows = expandRules(currentPolicy.allowed_vendor_targets);
    renderRows();
    setStatus("Approved destinations saved.", "success");
  } catch (error) {
    setStatus(`Save failed: ${error.message}`, "error");
  } finally {
    saveTargetsBtn.disabled = false;
  }
}

async function loadTargets() {
  try {
    const data = await fetchJson("/api/status");
    currentPolicy = data.policy;
    localRows = expandRules(currentPolicy.allowed_vendor_targets);
    renderRows();
    setStatus("Loaded current destination registry.");
  } catch (error) {
    setStatus(`Failed to load destinations: ${error.message}`, "error");
  }
}

bulkImportBtn.addEventListener("click", importBulkRules);
importSolanaPresetBtn.addEventListener("click", importSolanaPreset);
importBaseDemoBtn.addEventListener("click", importBaseDemoPreset);
addRowBtn.addEventListener("click", () => addRow());
saveTargetsBtn.addEventListener("click", saveTargets);

loadTargets();
