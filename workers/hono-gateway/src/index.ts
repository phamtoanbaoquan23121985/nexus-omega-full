import { Hono } from "hono";
import { cors } from "hono/cors";

type Bindings = {
  NEXUS_CONTROL_PLANE_URL: string;
  ARTIFACTS: {
    get(name: string): { info(): Promise<unknown>; createToken(scope: string, ttl: number): Promise<{ plaintext: string }> };
    create(name: string): Promise<unknown>;
  };
};

const app = new Hono<{ Bindings: Bindings }>();

app.use("*", cors());

app.get("/", (c) =>
  c.json({
    service: "nexus-omega-hono-gateway",
    status: "ok",
    control_plane: c.env.NEXUS_CONTROL_PLANE_URL,
  })
);

app.post("/artifacts/repos/:name", async (c) => {
  const name = c.req.param("name");
  try {
    const created = await c.env.ARTIFACTS.create(name);
    return c.json({ ok: true, repo: created }, 201);
  } catch (err) {
    return c.json({ ok: false, error: err instanceof Error ? err.message : String(err) }, 400);
  }
});

app.post("/artifacts/repos/:name/token", async (c) => {
  const name = c.req.param("name");
  try {
    const repo = c.env.ARTIFACTS.get(name);
    const tok = await repo.createToken("write", 300);
    return c.json({ ok: true, token: tok.plaintext });
  } catch (err) {
    return c.json({ ok: false, error: err instanceof Error ? err.message : String(err) }, 400);
  }
});

app.all("/v1/*", async (c) => {
  const target = new URL(c.req.path, c.env.NEXUS_CONTROL_PLANE_URL);
  const reqUrl = new URL(c.req.url);
  target.search = reqUrl.search;

  const headers = new Headers(c.req.raw.headers);
  headers.delete("host");

  const res = await fetch(target.toString(), {
    method: c.req.method,
    headers,
    body: c.req.method === "GET" || c.req.method === "HEAD" ? undefined : c.req.raw.body,
  });

  return new Response(res.body, {
    status: res.status,
    headers: res.headers,
  });
});

export default app;
