const GATEWAY = "https://nexus-omega-hono-gateway.hyperion-ceo.workers.dev";

const tokenEl = document.getElementById("token");
const tenantEl = document.getElementById("tenant");
const memQueryEl = document.getElementById("memQuery");
const outEl = document.getElementById("output");

async function loadConfig() {
  const { nexusToken = "", nexusTenant = "tenant-a" } = await chrome.storage.local.get([
    "nexusToken",
    "nexusTenant",
  ]);
  tokenEl.value = nexusToken;
  tenantEl.value = nexusTenant;
}

async function apiCall(path, method = "GET", body = null) {
  const headers = {};
  if (tokenEl.value.trim()) {
    headers["Authorization"] = `Bearer ${tokenEl.value.trim()}`;
  }
  if (body !== null) {
    headers["Content-Type"] = "application/json";
  }
  const res = await fetch(`${GATEWAY}${path}`, {
    method,
    headers,
    body: body !== null ? JSON.stringify(body) : undefined,
  });
  const text = await res.text();
  outEl.textContent = `HTTP ${res.status}\n${text}`;
}

document.getElementById("saveCfg").addEventListener("click", async () => {
  await chrome.storage.local.set({
    nexusToken: tokenEl.value.trim(),
    nexusTenant: tenantEl.value.trim() || "tenant-a",
  });
  outEl.textContent = "Settings saved.";
});

document.getElementById("btnHealth").addEventListener("click", async () => {
  try {
    await apiCall("/v1/health");
  } catch (err) {
    outEl.textContent = `Error: ${err.message}`;
  }
});

document.getElementById("btnExec").addEventListener("click", async () => {
  try {
    await apiCall("/v1/executions", "POST", {
      name: "chrome-ext-job",
      backend: "linux-native",
      command: ["/bin/true"],
    });
  } catch (err) {
    outEl.textContent = `Error: ${err.message}`;
  }
});

document.getElementById("btnSearch").addEventListener("click", async () => {
  try {
    const ns = encodeURIComponent(tenantEl.value.trim() || "tenant-a");
    await apiCall(`/v1/memory/${ns}/search`, "POST", {
      query: memQueryEl.value.trim() || "status",
      searchMode: "memories",
    });
  } catch (err) {
    outEl.textContent = `Error: ${err.message}`;
  }
});

void loadConfig();
