import assert from "node:assert/strict";
import { join } from "node:path";
import { test } from "node:test";
import { setTimeout as delay } from "node:timers/promises";
import { build } from "esbuild";
import { convertV4MiniflareOptions, Miniflare, Response } from "miniflare";

// workerd owns SQLite, alarms, actor identity and the loopback entrypoint.
// Replace only the container ports/lifecycle and the billable AI service.
const fixture = `
  import { RoamBox as Box, RoamInference as Inference } from "./roam.ts";
  import { PRIMARY } from "./common.ts";

  export class RoamInference extends Inference {
    constructor(ctx, env) {
      super(ctx, { ...env, AI: { run: async (model, input) =>
        (await env.MODEL.fetch("https://fixture.invalid/", {
          method: "POST", body: JSON.stringify({ model, input }),
        })).json() } });
    }
  }

  // Three SQLite rows including a short final chunk and distinct bytes across boundaries.
  const snapshot = Uint8Array.from({ length: 2 * 524288 + 17 }, (_, i) => i % 251);
  class Container {
    images = { base: "test" };
    running = false;
    events = [];
    async interceptOutboundHttp(host, handler) {
      if (host !== "rhizo.internal") throw Error();
      this.previous = this.handler;
      this.handler = handler;
    }
    start({ image, enableInternet, env }) {
      if (this.running || image !== this.images.base || enableInternet !== false ||
          !this.handler || !env.CONTROL || env.PRIMARY !== PRIMARY || env.PUBLIC_HOST !== "pi.example") throw Error();
      this.env = env;
      this.running = true;
      this.events.push("start");
    }
    async setInactivityTimeout(ms) { this.idle = ms; }
    async destroy() { this.running = false; this.events.push("destroy"); }
    getTcpPort(port) {
      if (!this.running) throw Error();
      return { fetch: async (url, init) => {
        const req = new Request(url, init);
        if (port === 8787) return new Response("app", {
          headers: { "Set-Cookie": "test=discard", "Access-Control-Allow-Origin": "*" },
        });
        if (port !== 8788) throw Error();
        if (req.headers.get("Authorization") !== "Bearer " + this.env.CONTROL || req.method !== "POST")
          return new Response(null, { status: 403 });
        const path = new URL(req.url).pathname;
        this.events.push(path);
        if (this.failure === path) return new Response(null, { status: 503 });
        if (path === "/start") {
          const bytes = new Uint8Array(await req.arrayBuffer());
          this.events.push(!bytes.length ? "fresh" :
            bytes.length === snapshot.length && bytes.every((v, i) => snapshot[i] === v) ? "restored" : "corrupt");
          return new Response("ready");
        }
        if (path === "/link") return new Response("x".repeat(43));
        if (path === "/save") return new Response(snapshot.slice());
        throw Error();
      }};
    }
  }

  export class RoamBox extends Box {
    constructor(ctx, env) {
      Object.defineProperty(ctx, "container", { value: new Container() });
      super(ctx, env);
    }
    async inspect() {
      const { container, storage } = this.ctx;
      const chunks = storage.kv.get("size") ?
        [...storage.sql.exec("SELECT length(data) AS bytes FROM checkpoint ORDER BY part")].map(row => row.bytes) : [];
      return { ...this.status(), chunks, running: container.running, events: container.events,
        until: Number(container.env?.UNTIL), idle: container.idle, alarm: await storage.getAlarm() };
    }
    async simulate(action) {
      const { container, storage } = this.ctx;
      if (action === "expire") storage.kv.put("lease", { ...storage.kv.get("lease"), until: Date.now() - 1 });
      else if (action === "alarm") await this.alarm();
      else if (action === "crash") container.running = false;
      else container.failure = action;
    }
    async infer(which) {
      const { handler, previous } = this.ctx.container;
      return (which === "stale" ? previous : handler).fetch(
        "http://rhizo.internal/v1/" + (which === "other" ? "models" : "chat/completions"), {
          method: "POST", headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ model: which === "wrong" ? "other" : PRIMARY, stream: true,
            messages: [{ role: "user", content: "hi" }], tools: [{ name: "discard" }] }),
        });
    }
  }
  export default {
    async fetch(request, env) {
      const { op, name, arg } = await request.json();
      const box = env.ROAM.getByName(name);
      if (op === "open") return box.open("pi.example", arg.expires, arg.recover);
      if (op === "save") return box.sleep();
      if (op === "app") return box.fetch("http://pi.example/");
      if (op === "infer") return box.infer(arg);
      if (op === "simulate") await box.simulate(arg);
      return Response.json(await box.inspect());
    },
  };
`;

async function boot(t) {
  const { outputFiles } = await build({
    stdin: { contents: fixture, resolveDir: join(import.meta.dirname, "../src") },
    platform: "browser", conditions: ["workerd", "worker"], format: "esm", target: "esnext",
    bundle: true, write: false, external: ["cloudflare:*", "node:*"],
  });
  const calls = [], outbound = [];
  const worker = new Miniflare(convertV4MiniflareOptions({
    name: "roam-test", script: outputFiles[0].text, modules: true, cf: false,
    compatibilityDate: "2026-12-01", durableObjects: { ROAM: { className: "RoamBox", useSQLite: true } },
    outboundService(request) {
      outbound.push(request.url);
      return new Response(null, { status: 403 });
    },
    serviceBindings: { async MODEL(request) {
      calls.push(await request.json());
      const message = { role: "assistant", content: "local answer" };
      return Response.json({ choices: [{ message, finish_reason: "stop" }] });
    } },
  }));
  t.after(async () => {
    await worker.dispose();
    assert.deepEqual(outbound, []);
  });
  async function send(op, arg, status = 200, name = "one") {
    const result = await worker.dispatchFetch("https://pi.example/", {
      method: "POST", body: JSON.stringify({ op, name, arg }),
    });
    const text = await result.text();
    assert.equal(result.status, status, op + ": " + text.slice(0, 150));
    if (op === "app") {
      assert.equal(result.headers.get("set-cookie"), null);
      assert.equal(result.headers.get("access-control-allow-origin"), null);
      assert.match(result.headers.get("cache-control"), /no-store/);
    }
    return result.headers.get("content-type")?.includes("application/json") ? JSON.parse(text) : text;
  }
  return { send, calls };
}

test("Roam leases meter the loopback and preserve a private multi-row checkpoint across generations", async t => {
  const { send, calls } = await boot(t);
  const expires = Date.now() + 300_000;
  await send("open", { expires: Date.now() + 30_000 }, 403);
  await send("app", null, 409);
  const link = await send("open", { expires });
  assert.match(link.path, /^\/_pi-roam\/sign-in\/owner\/#x{43}$/);
  const active = await send("status");
  assert.equal(active.activeUntil, expires);
  assert.equal(active.until, expires);
  assert.equal(active.alarm, expires);
  assert.ok(active.idle > 30 * 60_000);
  assert.deepEqual(active.events, ["start", "/start", "fresh", "/link"]);
  assert.equal(await send("app"), "app");
  await send("infer", "other", 403);
  await send("infer", "wrong", 403);
  assert.match(await send("infer"), /local answer/);
  await send("infer", null, 429);
  assert.equal(calls.length, 1);
  assert.equal(calls[0].input.tools, undefined);
  assert.equal(calls[0].input.store, false);
  assert.equal(calls[0].input.max_tokens, 4096);
  await send("save");
  const saved = await send("status");
  assert.equal(saved.activeUntil, null);
  assert.equal(saved.running, false);
  assert.equal(saved.alarm, null);
  assert.deepEqual(saved.chunks, [524288, 524288, 17]);
  assert.deepEqual((await send("status", null, 200, "other")).chunks, []);
  await send("open", { expires });
  assert.deepEqual((await send("status")).events.slice(-4), ["start", "/start", "restored", "/link"]);
  await delay(1050); // Let the one-second throttle expire before checking stale generation denial.
  await send("infer", "stale", 429);
  assert.match(await send("infer"), /local answer/);
  assert.equal(calls.length, 2);
  await send("simulate", "expire");
  await send("app", null, 409);
  const closed = await send("simulate", "alarm");
  assert.equal(closed.running, false);
  assert.deepEqual(closed.events.slice(-2), ["/save", "destroy"]);
});

test("Roam cleans up a failed boot, preserves a live app on link failure and requires explicit crash recovery", async t => {
  const { send, calls } = await boot(t);
  const expires = Date.now() + 3600_000;
  await send("simulate", "/start");
  await send("open", { expires }, 503);
  const failed = await send("status");
  assert.equal(failed.running, false);
  assert.equal(failed.activeUntil, null);
  assert.deepEqual(failed.events, ["start", "/start", "destroy"]);
  await send("simulate", null);
  await send("open", { expires, recover: true });
  const active = await send("simulate", "/link");
  assert.ok(active.activeUntil <= Date.now() + 30 * 60_000);
  await send("open", { expires }, 503);
  assert.equal(await send("app"), "app");
  await send("simulate", "/save");
  await send("save", null, 503);
  const closing = await send("status");
  assert.equal(closing.needsSave, true);
  assert.equal(closing.activeUntil, null);
  await send("infer", null, 429);
  await send("simulate", null);
  await send("save");
  await send("open", { expires });
  assert.equal((await send("simulate", "crash")).interrupted, true);
  await send("open", { expires }, 409);
  await send("open", { expires, recover: true });
  assert.deepEqual((await send("status")).events.slice(-2), ["restored", "/link"]);
  assert.deepEqual(calls, []);
});
