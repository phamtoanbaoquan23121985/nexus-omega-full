import React, { useState } from "react";
import { QueryClient, QueryClientProvider, useQuery } from "@tanstack/react-query";
import { Activity, Cpu, Database, KeyRound, Play, ShieldAlert, Terminal } from "lucide-react";
import { apiFetch } from "./api";

const queryClient = new QueryClient();

type Tab = "overview" | "executions" | "runtime" | "evidence" | "billing" | "memory" | "roadmap";

function CommandCenter() {
  const [tab, setTab] = useState<Tab>("overview");
  const [token, setToken] = useState<string>("");
  const [tenant, setTenant] = useState<string>("tenant-a");
  const [execName, setExecName] = useState<string>("demo-job");
  const [execCmd, setExecCmd] = useState<string>("/bin/true");
  const [selectedExecId, setSelectedExecId] = useState<string>("");
  const [memText, setMemText] = useState<string>("");
  const [memQuery, setMemQuery] = useState<string>("");
  const [actionLog, setActionLog] = useState<string>("");

  const health = useQuery({
    queryKey: ["health"],
    queryFn: () => apiFetch<{ status: string; timestamp: string }>("/v1/health", token),
    refetchInterval: 10000,
  });

  const ready = useQuery({
    queryKey: ["ready"],
    queryFn: () => apiFetch<{ status: string; store_ready: boolean; schema_version: number }>("/v1/ready", token),
  });

  const caps = useQuery({
    queryKey: ["capabilities", token],
    queryFn: () => apiFetch<{ api_version: string; platform: string; arch: string; backends: string[]; auth_enabled: boolean }>("/v1/capabilities", token),
  });

  const executions = useQuery({
    queryKey: ["executions", token],
    queryFn: () => apiFetch<{ executions: Array<{ id: string; name: string; backend: string; state: string }> }>("/v1/executions", token),
  });

  const usage = useQuery({
    queryKey: ["usage", tenant, token],
    queryFn: () => apiFetch<Record<string, unknown>>(`/v1/usage/${encodeURIComponent(tenant)}`, token),
    enabled: tab === "billing" && tenant.trim().length > 0,
  });

  async function runAction(label: string, fn: () => Promise<unknown>) {
    try {
      const res = await fn();
      setActionLog(`${label}: ${JSON.stringify(res, null, 2)}`);
      void executions.refetch();
      void usage.refetch();
    } catch (e) {
      setActionLog(`${label} ERROR: ${e instanceof Error ? e.message : String(e)}`);
    }
  }

  const navItems: Array<{ id: Tab; label: string; icon: React.ReactNode }> = [
    { id: "overview", label: "Overview", icon: <Activity size={16} /> },
    { id: "executions", label: "Execution", icon: <Play size={16} /> },
    { id: "runtime", label: "Runtime", icon: <Cpu size={16} /> },
    { id: "evidence", label: "Evidence", icon: <Terminal size={16} /> },
    { id: "billing", label: "Keys & Usage", icon: <KeyRound size={16} /> },
    { id: "memory", label: "Memory", icon: <Database size={16} /> },
    { id: "roadmap", label: "Security / Settings", icon: <ShieldAlert size={16} /> },
  ];

  const cardStyle: React.CSSProperties = {
    background: "#111827",
    border: "1px solid #1f2937",
    borderRadius: 8,
    padding: 16,
    marginBottom: 16,
  };

  const inputStyle: React.CSSProperties = {
    background: "#0b0f17",
    border: "1px solid #374151",
    color: "#e2e8f0",
    borderRadius: 6,
    padding: "8px 10px",
    fontSize: 13,
  };

  const btnStyle: React.CSSProperties = {
    background: "#2563eb",
    color: "#fff",
    border: "none",
    borderRadius: 6,
    padding: "8px 12px",
    cursor: "pointer",
    fontSize: 13,
    fontWeight: 600,
  };

  return (
    <div style={{ minHeight: "100vh", display: "flex", flexDirection: "column" }}>
      <header style={{ display: "flex", justifyContent: "space-between", alignItems: "center", padding: "12px 20px", borderBottom: "1px solid #1f2937", background: "#0f172a", flexWrap: "wrap", gap: 12 }}>
        <div style={{ fontWeight: 700, fontSize: 16 }}>NEXUS Ω Command Center</div>
        <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
          <input
            type="password"
            placeholder="Bearer Token / Tenant API Key"
            value={token}
            onChange={(e) => setToken(e.target.value)}
            style={{ ...inputStyle, width: 240 }}
          />
          <input
            placeholder="Tenant / Namespace"
            value={tenant}
            onChange={(e) => setTenant(e.target.value)}
            style={{ ...inputStyle, width: 130 }}
          />
        </div>
      </header>

      <div style={{ display: "flex", flex: 1, flexWrap: "wrap" }}>
        <nav style={{ width: 210, borderRight: "1px solid #1f2937", padding: 12, display: "flex", flexDirection: "column", gap: 6 }}>
          {navItems.map((item) => (
            <button
              key={item.id}
              onClick={() => setTab(item.id)}
              style={{
                display: "flex",
                alignItems: "center",
                gap: 8,
                padding: "9px 12px",
                borderRadius: 6,
                border: "none",
                cursor: "pointer",
                textAlign: "left",
                background: tab === item.id ? "#1e293b" : "transparent",
                color: tab === item.id ? "#60a5fa" : "#cbd5e1",
                fontWeight: tab === item.id ? 600 : 400,
              }}
            >
              {item.icon}
              {item.label}
            </button>
          ))}
        </nav>

        <main style={{ flex: 1, padding: 20, minWidth: 300 }}>
          {tab === "overview" && (
            <div>
              <div style={cardStyle}>
                <h3 style={{ marginTop: 0 }}>Control Plane Health & Readiness</h3>
                <p>Health: <strong>{health.data?.status ?? (health.isError ? "error" : "loading...")}</strong></p>
                <p>Store Ready: <strong>{ready.data ? String(ready.data.store_ready) : (ready.isError ? "error" : "loading...")}</strong> (Schema v{ready.data?.schema_version ?? "-"})</p>
                <p>Executions Tracked: <strong>{executions.data?.executions?.length ?? 0}</strong></p>
              </div>
            </div>
          )}

          {tab === "executions" && (
            <div>
              <div style={cardStyle}>
                <h3 style={{ marginTop: 0 }}>Create Execution</h3>
                <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
                  <input value={execName} onChange={(e) => setExecName(e.target.value)} placeholder="Name" style={inputStyle} />
                  <input value={execCmd} onChange={(e) => setExecCmd(e.target.value)} placeholder="Command" style={inputStyle} />
                  <button
                    style={btnStyle}
                    onClick={() =>
                      runAction("Create Execution", () =>
                        apiFetch("/v1/executions", token, {
                          method: "POST",
                          body: JSON.stringify({ name: execName, backend: "linux-native", command: [execCmd] }),
                        })
                      )
                    }
                  >
                    Create
                  </button>
                </div>
              </div>
              <div style={cardStyle}>
                <h3 style={{ marginTop: 0 }}>Executions</h3>
                {(executions.data?.executions ?? []).map((ex) => (
                  <div key={ex.id} style={{ display: "flex", justifyContent: "space-between", alignItems: "center", padding: "8px 0", borderBottom: "1px solid #1f2937", gap: 8, flexWrap: "wrap" }}>
                    <span><code>{ex.id}</code> · {ex.name} · <strong>{ex.state}</strong></span>
                    <div style={{ display: "flex", gap: 6 }}>
                      <button style={btnStyle} onClick={() => runAction("Start", () => apiFetch(`/v1/executions/${ex.id}/start`, token, { method: "POST" }))}>Start</button>
                      <button style={{ ...btnStyle, background: "#d97706" }} onClick={() => runAction("Terminate", () => apiFetch(`/v1/executions/${ex.id}/terminate`, token, { method: "POST" }))}>Stop</button>
                      <button style={{ ...btnStyle, background: "#dc2626" }} onClick={() => runAction("Kill", () => apiFetch(`/v1/executions/${ex.id}/kill`, token, { method: "POST" }))}>Kill</button>
                      <button style={{ ...btnStyle, background: "#334155" }} onClick={() => { setSelectedExecId(ex.id); setTab("evidence"); }}>Evidence</button>
                    </div>
                  </div>
                ))}
              </div>
            </div>
          )}

          {tab === "runtime" && (
            <div style={cardStyle}>
              <h3 style={{ marginTop: 0 }}>Runtime Capabilities</h3>
              <pre style={{ overflowX: "auto" }}>{JSON.stringify(caps.data ?? caps.error, null, 2)}</pre>
            </div>
          )}

          {tab === "evidence" && (
            <div style={cardStyle}>
              <h3 style={{ marginTop: 0 }}>Execution Evidence & Events</h3>
              <div style={{ display: "flex", gap: 8, marginBottom: 12 }}>
                <input value={selectedExecId} onChange={(e) => setSelectedExecId(e.target.value)} placeholder="Execution ID" style={{ ...inputStyle, width: 260 }} />
                <button style={btnStyle} onClick={() => runAction("Get Evidence", () => apiFetch(`/v1/executions/${encodeURIComponent(selectedExecId)}/evidence`, token))}>Load Evidence</button>
                <button style={{ ...btnStyle, background: "#334155" }} onClick={() => runAction("Get Events", () => apiFetch(`/v1/executions/${encodeURIComponent(selectedExecId)}/events`, token))}>Load Events</button>
              </div>
            </div>
          )}

          {tab === "billing" && (
            <div style={cardStyle}>
              <h3 style={{ marginTop: 0 }}>API Keys & Tenant Usage ({tenant})</h3>
              <div style={{ display: "flex", gap: 8, marginBottom: 12 }}>
                <button
                  style={btnStyle}
                  onClick={() =>
                    runAction("Issue Key", () =>
                      apiFetch("/v1/keys", token, {
                        method: "POST",
                        body: JSON.stringify({ tenant_id: tenant, quota: { max_executions: 100, max_cpu_micros: 10000000 } }),
                      })
                    )
                  }
                >
                  Issue Key for {tenant}
                </button>
              </div>
              <pre style={{ overflowX: "auto" }}>{JSON.stringify(usage.data ?? usage.error, null, 2)}</pre>
            </div>
          )}

          {tab === "memory" && (
            <div style={cardStyle}>
              <h3 style={{ marginTop: 0 }}>Supermemory Gateway ({tenant})</h3>
              <div style={{ display: "flex", gap: 8, marginBottom: 10, flexWrap: "wrap" }}>
                <input value={memText} onChange={(e) => setMemText(e.target.value)} placeholder="Memory content" style={{ ...inputStyle, width: 260 }} />
                <button style={btnStyle} onClick={() => runAction("Memory Add", () => apiFetch(`/v1/memory/${encodeURIComponent(tenant)}/document`, token, { method: "POST", body: JSON.stringify({ content: memText, dreaming: "instant" }) }))}>Add</button>
              </div>
              <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
                <input value={memQuery} onChange={(e) => setMemQuery(e.target.value)} placeholder="Search query" style={{ ...inputStyle, width: 260 }} />
                <button style={btnStyle} onClick={() => runAction("Memory Search", () => apiFetch(`/v1/memory/${encodeURIComponent(tenant)}/search`, token, { method: "POST", body: JSON.stringify({ query: memQuery, searchMode: "memories" }) }))}>Search</button>
                <button style={{ ...btnStyle, background: "#334155" }} onClick={() => runAction("Memory Profile", () => apiFetch(`/v1/memory/${encodeURIComponent(tenant)}/profile`, token))}>Profile</button>
              </div>
            </div>
          )}

          {tab === "roadmap" && (
            <div style={cardStyle}>
              <h3 style={{ marginTop: 0 }}>CIU Manager / HELLGATE Policies / System Settings</h3>
              <p style={{ color: "#94a3b8" }}>
                Status: <strong>NOT IMPLEMENTED</strong> — Backend endpoints for CIU template CRUD, HELLGATE policy listing, and system configuration are not yet exposed in <code>control-plane/internal/api/server.go</code>. No placeholder actions are shown.
              </p>
            </div>
          )}

          {actionLog && (
            <div style={cardStyle}>
              <h4 style={{ marginTop: 0 }}>Live API Response</h4>
              <pre style={{ overflowX: "auto", margin: 0, fontSize: 12 }}>{actionLog}</pre>
            </div>
          )}
        </main>
      </div>
    </div>
  );
}

export default function App() {
  return (
    <QueryClientProvider client={queryClient}>
      <CommandCenter />
    </QueryClientProvider>
  );
}
