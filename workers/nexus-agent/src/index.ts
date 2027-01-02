import { Agent, callable, routeAgentRequest } from "agents";

export interface Env {
  NexusAgent: DurableObjectNamespace<NexusAgent>;
  NEXUS_CONTROL_PLANE_URL: string;
}

export type AgentState = {
  executionsCount: number;
  lastHealthStatus: string;
  lastUpdated: string;
};

export class NexusAgent extends Agent<Env, AgentState> {
  initialState: AgentState = {
    executionsCount: 0,
    lastHealthStatus: "unknown",
    lastUpdated: "",
  };

  @callable()
  async getHealth(): Promise<unknown> {
    const res = await fetch(`${this.env.NEXUS_CONTROL_PLANE_URL}/v1/health`);
    const data = await res.json();
    this.setState({
      ...this.state,
      lastHealthStatus: res.ok ? "ok" : `error:${res.status}`,
      lastUpdated: new Date().toISOString(),
    });
    return data;
  }

  @callable()
  async createExecution(name: string, command: string[], token = ""): Promise<unknown> {
    const headers: Record<string, string> = { "Content-Type": "application/json" };
    if (token) headers["Authorization"] = `Bearer ${token}`;
    const res = await fetch(`${this.env.NEXUS_CONTROL_PLANE_URL}/v1/executions`, {
      method: "POST",
      headers,
      body: JSON.stringify({ name, backend: "linux-native", command }),
    });
    const data = await res.json();
    if (res.ok) {
      this.setState({
        ...this.state,
        executionsCount: this.state.executionsCount + 1,
        lastUpdated: new Date().toISOString(),
      });
    }
    return data;
  }

  @callable()
  async searchMemory(namespace: string, query: string, token = ""): Promise<unknown> {
    const headers: Record<string, string> = { "Content-Type": "application/json" };
    if (token) headers["Authorization"] = `Bearer ${token}`;
    const res = await fetch(
      `${this.env.NEXUS_CONTROL_PLANE_URL}/v1/memory/${encodeURIComponent(namespace)}/search`,
      {
        method: "POST",
        headers,
        body: JSON.stringify({ query, searchMode: "memories" }),
      }
    );
    return res.json();
  }
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    return (
      (await routeAgentRequest(request, env)) ??
      new Response("NEXUS Omega Agent Worker Ready", { status: 200 })
    );
  },
};
