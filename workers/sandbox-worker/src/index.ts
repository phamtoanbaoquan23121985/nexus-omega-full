import { getSandbox, Sandbox } from "@cloudflare/sandbox";

export { Sandbox };

export interface Env {
  Sandbox: DurableObjectNamespace<Sandbox>;
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    if (request.method !== "POST") {
      return Response.json({ service: "nexus-omega-sandbox", status: "ok" });
    }
    const body = (await request.json().catch(() => ({}))) as {
      id?: string;
      command?: string;
    };
    const sandbox = getSandbox(env.Sandbox, body.id || "default");
    const result = await sandbox.exec(body.command || 'python3 -c "print(2 + 2)"');
    return Response.json({
      success: result.success,
      exitCode: result.exitCode,
      stdout: result.stdout,
      stderr: result.stderr,
    });
  },
};
