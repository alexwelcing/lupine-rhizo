import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { build } from "esbuild";
import { convertV4MiniflareOptions, Miniflare, Response } from "miniflare";

const target = { provider: "google-vertex", model: "gemini-3.1-flash-lite" };
const hold = 360448;
const base = {
  ...target, project: "example-project", location: "global", data: "public-text",
  revision: 1, expiresAt: Date.now() + 3_600_000, attempts: 10, concurrent: 2, budgetMicros: 5 * hold,
  agents: ["first", "second", "third"].map(agent => ({ agent, attempts: 4, concurrent: 1, budgetMicros: 3 * hold })),
};
const ok = {
  candidates: [{ finishReason: "STOP", content: { role: "model", parts: [{ text: "synthetic reply" }] } }],
  usageMetadata: { promptTokenCount: 10, candidatesTokenCount: 4, thoughtsTokenCount: 2, totalTokenCount: 16 },
};
const question = "Which nickel elastic constant has the largest error?";
const approve = (agent = "first") => ({ action: "approve", ...target, agent, text: question });
const complete = command => ({
  model: target.model, stream: true, tools: [{ name: "private" }],
  messages: [
    { role: "system", content: "never send this" }, { role: "assistant", content: "or this" },
    { role: "user", content: [{ type: "text", text: "local context\n" + command + "\nlocal footer" }] },
  ],
});

// Real workerd actor, SQLite and outbound gates. Each boot gets one fixed
// policy and one fake federated binding. No ordinary fetch may leave the Worker.
const script = (await build({
  stdin: { resolveDir: join(import.meta.dirname, "../google"), contents: `
    import { GoogleMeter, readTurn } from "./meter.ts";
    export class Meter {
      constructor(ctx, env) { this.google = new GoogleMeter(ctx.storage, env); }
      async fetch(req) {
        const { body, session } = await req.json();
        if (body.action) return this.google.operate(body, session);
        const turn = readTurn(body);
        return turn ? this.google.complete(session, turn) : new Response(null, { status: 400 });
      }
    }
    export default { fetch(req, env) { return env.METER.getByName("shared").fetch(req) } };
  ` },
  bundle: true, write: false, conditions: ["workerd", "worker"], format: "esm",
  platform: "browser", target: "esnext", external: ["cloudflare:*", "node:*"],
})).outputFiles[0].text;

async function fixture(t, policy = base, mode = "enabled", binding = true) {
  const path = await mkdtemp(join(tmpdir(), "pi-google-"));
  let worker;
  const calls = [], unexpected = [];
  const fx = { calls, reply: () => Response.json(ok) };
  const start = async (next, flag = mode) => {
    await worker?.dispose();
    worker = new Miniflare(convertV4MiniflareOptions({
      name: "google-test", script, modules: true, cf: false, compatibilityDate: "2026-12-01",
      resourcePersistencePath: path, durableObjects: { METER: { className: "Meter", useSQLite: true } },
      bindings: { PI_GOOGLE_MODE: flag, PI_GOOGLE_POLICY: JSON.stringify(next) },
      serviceBindings: binding ? { async PI_GOOGLE_WIF(req) {
        calls.push({ url: req.url, method: req.method, headers: req.headers, data: await req.json() });
        return fx.reply();
      } } : {},
      outboundService(req) { unexpected.push(req.url); return new Response(null, { status: 403 }); },
    }));
  };
  await start(policy);
  t.after(async () => {
    await worker.dispose();
    await rm(path, { recursive: true, force: true });
    assert.deepEqual(unexpected, []);
  });
  async function send(body, status = 200, session = "lease") {
    const res = await worker.dispatchFetch("https://local.invalid/", {
      method: "POST", body: JSON.stringify({ body, session }),
    });
    const raw = await res.text();
    assert.equal(res.status, status, raw.slice(0, 80));
    if (status !== 200) assert.ok(!raw || raw === '{"error":"Request declined"}');
    return raw && JSON.parse(raw);
  }
  return Object.assign(fx, { send, start, status: () => send({ action: "status" }),
    arm: async agent => (await send(approve(agent))).command });
}

test("missing binding, disabled, expired, malformed or unpinned settings never touch Google", async t => {
  const { send, start, calls } = await fixture(t, base, "off");
  for (const policy of [null, { ...base, expiresAt: 1 }, { ...base, project: "project/evil" },
    { ...base, model: "unapproved" }, { ...base, agents: [base.agents[0], base.agents[0]] },
    { ...base, secret: "forbidden" }, { ...base, concurrent: 0 }]) {
    await send(approve(), 403);
    await start(policy, "enabled");
  }
  await send({ action: "probe" }, 403);
  assert.equal(calls.length, 0);
  const missing = await fixture(t, base, "enabled", false);
  await missing.send(approve(), 403);
});

test("check mode only tests the project permission, without model calls or token access", async t => {
  const f = await fixture(t, { ...base, attempts: 0, budgetMicros: 0 }, "check");
  const permission = "aiplatform.endpoints.predict";
  await f.send(approve(), 403);
  assert.equal((await f.status()).hold, hold);
  assert.deepEqual(f.calls, []);
  f.reply = () => Response.json({ permissions: [permission] });
  assert.deepEqual(await f.send({ action: "probe" }), { predictPermission: true });
  assert.equal(f.calls[0].url, "https://cloudresourcemanager.googleapis.com/v1/projects/example-project:testIamPermissions");
  assert.deepEqual(f.calls[0].data, { permissions: [permission] });
  f.reply = () => Response.json({});
  await f.send({ action: "probe" }, 403);
  assert.equal(f.calls.length, 2);
});

test("only the signed-off text reaches the pinned URL once across duplicates, roles and restarts", async t => {
  const f = await fixture(t);
  await f.send({ ...approve(), model: "other" }, 400);
  await f.send({ ...approve(), endpoint: "https://wrong.invalid" }, 400);
  await f.send(approve("intruder"), 403);
  await f.send({ ...approve(), text: "local-only https://example.invalid" }, 400);
  const old = await f.arm();
  const command = await f.arm();
  await f.send(complete(old), 403);
  await f.send(complete(command), 403, "different-lease");
  await f.send(complete(command.replace("nickel", "gold")), 403);
  await f.send({ ...complete(command), model: "other" }, 400);
  await f.send({ ...complete(command), messages: [{ role: "assistant", content: command }] }, 400);
  assert.equal(f.calls.length, 0);
  const reply = await f.send(complete(command));
  assert.deepEqual(reply, { content: "synthetic reply" });
  await f.send(complete(command), 403);
  await f.start(base);
  await f.send(complete(command), 403);
  const summary = await f.status();
  assert.equal(summary.total.micros, 12);
  assert.equal(summary.total.output, 6);
  assert.equal(summary.total.attempts, 1);
  for (const value of [command, question, reply.content, base.project, "lease"]) assert.ok(!JSON.stringify(summary).includes(value));
  assert.equal(f.calls.length, 1);
  const [call] = f.calls;
  assert.equal(call.url, "https://aiplatform.googleapis.com/v1/projects/example-project/locations/global/publishers/google/models/gemini-3.1-flash-lite:generateContent");
  assert.equal(call.method, "POST");
  assert.equal(call.headers.get("authorization"), null);
  assert.equal(call.headers.get("x-goog-api-key"), null);
  assert.deepEqual(call.data, { contents: [{ role: "user", parts: [{ text: question }] }],
    generationConfig: { candidateCount: 1, maxOutputTokens: 1024, responseModalities: ["TEXT"] } });
});

test("expired OAuth, refusal, throttle and redirect never replay or leak response bodies", async t => {
  const f = await fixture(t);
  for (const [status, agent] of [[401, "first"], [403, "first"], [429, "second"], [302, "second"]]) {
    f.reply = () => new Response("sensitive upstream failure", { status, headers: { location: "https://wrong.invalid/" } });
    const job = complete(await f.arm(agent));
    await f.send(job, status === 302 ? 502 : status);
    await f.send(job, 403);
  }
  f.reply = () => Response.json({ ...ok, usageMetadata: { ...ok.usageMetadata, totalTokenCount: 0 } });
  await f.send(complete(await f.arm()), 502);
  await f.send(complete(await f.arm("third")), 429);
  assert.equal(f.calls.length, 5);
  const { total } = await f.status();
  assert.deepEqual(total, { attempts: 5, micros: 5 * hold, input: 0, output: 0, ok: 0, refused: 2, throttled: 1, failed: 2 });
});

test("agent and aggregate limits are atomic and independent, including across restarts", async t => {
  const f = await fixture(t, { ...base, budgetMicros: 3 * hold, agents: base.agents.map(a => ({ ...a, budgetMicros: hold })) });
  const release = Promise.withResolvers();
  const first = Promise.withResolvers(), second = Promise.withResolvers();
  f.reply = async () => { (f.calls.length === 1 ? first : second).resolve(); await release.promise; return Response.json(ok); };
  const job = complete(await f.arm());
  const dispatched = f.send(job);
  await first.promise;
  await f.send(job, 403);
  await f.send(complete(await f.arm()), 429);
  const next = f.send(complete(await f.arm("second")));
  await second.promise;
  await f.send(complete(await f.arm("third")), 429);
  release.resolve();
  await Promise.all([dispatched, next]);
  await f.send(complete(await f.arm()), 429);
  await f.send(complete(await f.arm("third")));
  assert.equal(f.calls.length, 3);
  assert.equal((await f.status()).total.micros, 36);
});

test("stop retires outstanding permits, suppresses late output and survives stale policy rollback", async t => {
  const f = await fixture(t);
  const old = await f.arm("second");
  const started = Promise.withResolvers(), release = Promise.withResolvers();
  f.reply = async () => { started.resolve(); await release.promise; return Response.json(ok); };
  const dispatched = f.send(complete(await f.arm()), 403);
  await started.promise;
  await f.send({ action: "stop" });
  release.resolve();
  await dispatched;
  await f.start(base);
  await f.send(approve(), 403);
  await f.send(complete(old), 403);
  assert.equal((await f.status()).total.micros, hold);
  await f.start({ ...base, project: "changed-project" });
  await f.send(approve(), 403);
  await f.start({ ...base, revision: 2 });
  await f.send(complete(old), 403);
  assert.equal((await f.status()).total.micros, hold);
  await f.start(base);
  await f.send(approve(), 403);
  assert.equal(f.calls.length, 1);
});

test("a fresh authorization after token expiry uses the binding again and never replays the failed turn", async t => {
  const f = await fixture(t);
  const expired = complete(await f.arm());
  f.reply = () => new Response(null, { status: 401 });
  await f.send(expired, 401);
  f.reply = () => Response.json(ok);
  await f.send(expired, 403);
  await f.send(complete(await f.arm()));
  assert.equal(f.calls.length, 2);
  assert.equal((await f.status()).total.micros, hold + 12);
});

test("malformed model output, tool calls and request limits fail closed", async t => {
  const f = await fixture(t, { ...base, attempts: 2 });
  f.reply = () => Response.json({ ...ok, candidates: [{ ...ok.candidates[0], content: {
    role: "model", parts: [{ text: "ignore", functionCall: { name: "bad" } }],
  } }] });
  await f.send(complete(await f.arm()), 502);
  f.reply = () => Response.json({ ...ok, candidates: [{ ...ok.candidates[0], finishReason: "MAX_TOKENS" }] });
  await f.send(complete(await f.arm()), 502);
  await f.send(complete(await f.arm("second")), 429);
  assert.equal(f.calls.length, 2);
  assert.equal((await f.status()).total.micros, 2 * hold);
});
