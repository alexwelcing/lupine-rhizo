// Production Worker, service binding, Workflow and SQLite. Only the account
// JWKS, Worker token source and the external credential binding are fixtures.
import assert from "node:assert/strict";
import { createHash, generateKeyPairSync, randomBytes, randomUUID, sign } from "node:crypto";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { setTimeout as delay } from "node:timers/promises";
import { build } from "esbuild";
import { convertV4MiniflareOptions, Miniflare, Response, Request } from "miniflare";
import { benchmark } from "../src/benchmark.ts";

const bundle = async contents => (await build({
  stdin: { contents, resolveDir: join(import.meta.dirname, "../src") },
  bundle: true, write: false, conditions: ["workerd", "worker"], format: "esm",
  platform: "browser", target: "esnext", external: ["cloudflare:*", "node:*"],
})).outputFiles[0].text;
const [script, caller] = await Promise.all([
  process.env.GOOGLE_BUNDLE === "1" ? readFile(".wrangler/dry/worker.js", "utf8") :
    bundle('export * from "./worker"; export { default } from "./worker";'),
  bundle(`
    import { GooglePacket as Base } from "../tools/googlePacket";
    export class GooglePacket extends Base {
      constructor(ctx,env) { super(ctx,{...env,PACKET_IDENTITY:{getToken: async () => env.SIGNED}}); }
    }
    export default { fetch(req,env) {
      const outgoing = new Request(req);
      if (req.headers.has("X-Fixture-Origin")) outgoing.headers.set("Origin","https://test.invalid");
      return env.PACKET_GATE.fetch(outgoing);
    } }
  `),
]);

const id = () => randomBytes(16).toString("hex");
const { privateKey, publicKey } = generateKeyPairSync("ec", { namedCurve: "P-256" });
const jwk = { ...publicKey.export({ format: "jwk" }), kid: "fixture", alg: "ES256" };
const target = { provider: "google-vertex", model: "gemini-3.1-flash-lite" };
const packet = { id: randomUUID(), gateway: id(), account: id(), agenda: "agenda:verification:ni:now",
  digest: createHash("sha256").update(benchmark).digest("hex"),
  tasks: ["scout", "critic"].map(agent => ({ id: randomUUID(), worker: id(), agent })) };
const [scout, critic] = packet.tasks;
const hold = 360448;
const expiresAt = Date.now() + 3_600_000;
const base = { ...target, project: "example-project", location: "global", data: "public-text", packet,
  revision: 1, expiresAt, attempts: 3, concurrent: 2, budgetMicros: 3 * hold,
  agents: packet.tasks.map(({agent}) => ({ agent, expiresAt, attempts: 2, concurrent: 1, budgetMicros: 2 * hold })) };
const zero = { ...base, budgetMicros: 0, attempts: 0,
  agents: base.agents.map(a => ({ ...a, budgetMicros: 0, attempts: 0 })) };
const command = (task = scout, revision = 1, action = "execute") => ({ ...target, action,
  revision, packet: packet.id, task: task.id, agenda: packet.agenda, digest: packet.digest });
const issuer = "https://oidc.cloudflare.com/accounts/" + packet.account;
const encode = data => Buffer.from(JSON.stringify(data)).toString("base64url");
function jwt(task = scout, revision = 1, action = "execute", fields = {}, key = privateKey) {
  const iat = Math.floor(Date.now() / 1000);
  const data = encode({ alg: "ES256", kid: jwk.kid }) + "." + encode({
    iss: issuer, sub: "worker:" + task.worker, worker_id: task.worker, execution: "deployed",
    aud: ["urn:rhizo:pi-google", packet.gateway, revision, packet.id, task.id, action].join(":"),
    iat, exp: iat + 300, nbf: iat, jti: randomUUID(), ...fields });
  return data + "." + sign("sha256", Buffer.from(data), { key, dsaEncoding: "ieee-p1363" }).toString("base64url");
}
const ok = () => Response.json({
  candidates: [{ finishReason: "STOP", content: { role: "model", parts: [{ text: "fixture advice" }] } }],
  usageMetadata: { promptTokenCount: 10, candidatesTokenCount: 4, totalTokenCount: 14 },
});
const url = "https://rhizo.internal/google/packet";
async function fixture(t, initial = base, initialMode = "enabled") {
  const resourcePersistencePath = await mkdtemp(join(tmpdir(), "packet-"));
  let runtime;
  const f = { calls: [], other: [], reply: ok };
  const options = { modules: true, compatibilityDate: "2026-12-01", outboundService(req) {
    if (req.method === "GET" && req.url === issuer + "/.well-known/jwks.json" && !req.headers.has("Authorization"))
      return Response.json({ keys: [jwk] });
    f.other.push(req.url);
    return new Response(null, { status: 403 });
  } };
  async function start(policy, mode = "enabled", flag = mode) {
    await runtime?.dispose();
    const action = mode === "check" ? "check" : "execute";
    runtime = new Miniflare(convertV4MiniflareOptions({ cf: false, resourcePersistencePath, workers: [
      ...[scout, critic].map(task => ({
        ...options, name: task.agent, script: caller,
        bindings: { SIGNED: jwt(task, policy.revision, action),
          ASSIGNMENT: JSON.stringify(command(task, policy.revision, action)) },
        serviceBindings: { PACKET_GATE: { name: "pi", entrypoint: "AgentGoogle", props: { agent: task.agent } } },
        workflowExports: { GooglePacket: { name: "job-" + task.agent } },
      })),
      { ...options, name: "invoker", script: "export default {}",
        workflows: Object.fromEntries(packet.tasks.map(({agent}) => [agent,
          { name: "job-" + agent, scriptName: agent, className: "GooglePacket" }])) },
      { ...options, name: "pi", script, durableObjects: { PI: { className: "PiChat", useSQLite: true } },
        bindings: { PI_GOOGLE_POLICY: JSON.stringify(policy), PI_GOOGLE_MODE: mode, PI_GOOGLE_PACKETS: flag },
        serviceBindings: { async PI_GOOGLE_WIF(req) {
          f.calls.push({ url: req.url, method: req.method, headers: req.headers, data: await req.json() });
          return f.reply();
        } },
      },
    ] }));
  }
  t.after(async () => {
    await runtime.dispose();
    await rm(resourcePersistencePath, { recursive: true, force: true });
    assert.deepEqual(f.other, []);
  });
  await start(initial, initialMode);
  async function run(task, params = {}, instanceId = task.id) {
    const wf = await runtime.getBindings("invoker");
    const instance = await wf[task.agent].create({ id: instanceId, params });
    for (let i = 0; i < 180; i++) {
      const state = await instance.status();
      if (["complete", "errored"].includes(state.status)) return state;
      await delay(40);
    }
    throw Error("Workflow did not stop");
  }
  async function meter() {
    const pi = await runtime.getDurableObjectNamespace("PI", "pi");
    return pi.get(pi.idFromName("google:meter:v1"));
  }
  async function send(task = scout, { token = jwt(task), body = command(task), headers = {}, direct = false } = {}) {
    const req = new Request(url, { method: "POST", body: JSON.stringify(body),
      headers: { "Content-Type": "application/json", Authorization: "Bearer " + token, ...headers } });
    const res = direct ? await (await meter()).googlePacket({agent:task.agent}, req) :
      await (await runtime.getWorker(task.agent)).fetch(req);
    assert.match(res.headers.get("cache-control"), /no-store/);
    const result = await res.json();
    if (!res.ok) assert.deepEqual(result, { error: "Request declined" });
    return { status: res.status, ...result };
  }
  const control = async op => (await meter()).googleControl(op, "fixture");
  return Object.assign(f, { send, start, run, control, status: async () => (await control({action:"status"})).json(),
    ledger: async after => (await control({action:"ledger",agenda:packet.agenda,after})).json() });
}

test("no-inference packet rehearsal verifies two signed Workflow callers with no model, notebook or spend", async t => {
  const f = await fixture(t, zero, "check");
  for (const task of [scout, critic]) {
    const result = await f.run(task);
    assert.equal(result.status, "complete");
    assert.deepEqual(result.output, { ...command(task, 1, "check"), agent: task.agent,
      kind: "dry-run", attempts: 0, micros: 0 });
  }
  assert.equal((await f.send()).status, 403);
  assert.equal((await f.status()).total.attempts, 0);
  assert.equal((await f.status()).total.micros, 0);
  assert.deepEqual((await f.ledger()).items,[]);
  assert.deepEqual(f.calls, []);
});

test("real Workflow sends one centrally pinned public brief, preserves provenance, refuses a second delivery", async t => {
  const f = await fixture(t);
  const state = await f.run(scout);
  assert.equal(state.status, "complete");
  assert.deepEqual(state.output, { ...command(), agent: "scout", kind: "model-advice", content: "fixture advice" });
  assert.equal((await f.run(critic, { private: "context" })).status, "errored");
  assert.equal((await f.send()).status, 409);
  assert.equal(f.calls.length, 1);
  const [call] = f.calls;
  assert.equal(call.url, "https://aiplatform.googleapis.com/v1/projects/example-project/locations/global/publishers/google/models/gemini-3.1-flash-lite:generateContent");
  assert.deepEqual(call.data, { contents: [{ role: "user", parts: [{ text: benchmark }] }],
    generationConfig: { candidateCount: 1, maxOutputTokens: 1024, responseModalities: ["TEXT"] } });
  assert.equal(call.headers.get("Authorization"), null);
  assert.equal((await f.status()).total.micros, 9);
  await f.start(base);
  const ledger = await f.ledger();
  assert.equal(ledger.concept,"agenda/agenda:verification:ni:now");
  assert.equal(ledger.kind,"model-advice");
  assert.equal(ledger.items.length,1);
  assert.equal(ledger.items[0].outcome,"returned");
  assert.equal(ledger.items[0].micros,9);
  assert.equal(ledger.items[0].digest,packet.digest);
  assert.equal(ledger.items[0].task,scout.id);
  assert.doesNotMatch(JSON.stringify(ledger),/fixture advice|Ni elasticity|Bearer|worker:|example-project/);
  assert.deepEqual((await f.ledger(scout.id)).items,[]);
  assert.equal((await f.control({action:"ledger",agenda:"other"})).status,400);
});

test("the selector, a copied signature, previews and unapproved caller data grant nothing", async t => {
  const f = await fixture(t);
  const now = Math.floor(Date.now() / 1000);
  const fields = [
    { sub: "worker:" + critic.worker }, { worker_id: critic.worker }, { execution: "preview" },
    { preview_id: id() }, { iss: issuer + "/federated" }, { aud: "other" }, { jti: "" },
    { iat: now - 301, nbf: now - 301, exp: now - 1 }, { iat: now + 300, nbf: now + 300, exp: now + 600 },
    { exp: now + 600 },
  ];
  const forged = generateKeyPairSync("ec", { namedCurve: "P-256" }).privateKey;
  for (const token of [...fields.map(c => jwt(scout, 1, "execute", c)), jwt(critic), jwt(scout, 1, "check"),
    jwt(scout, 2), jwt(scout, 1, "execute", {}, forged), "unused"]) {
    assert.equal((await f.send(scout, { token })).status, 403);
    assert.equal((await f.send(scout, { token, direct: true })).status, 403);
  }
  for (const change of [{ provider: "other" }, { model: "other" }, { packet: randomUUID() },
    { task: critic.id }, { agenda: "other" }, { digest: id() + id() }, { revision: 2 },
    { agent: "scout" }, { text: benchmark }, { messages: [] }, { tools: [] }, { history: "private" }]) {
    assert.equal((await f.send(scout, { body: { ...command(), ...change } })).status, 403);
  }
  assert.equal((await f.send(scout, { headers: { "X-Fixture-Origin": "1" } })).status, 403);
  assert.equal((await f.control({action:"approve", ...target, agent:"scout", text:benchmark})).status, 403);
  assert.equal((await f.status()).total.attempts, 0);
  assert.deepEqual(f.calls, []);
});

test("mismatched switches, assignment collisions, changed public source and expired agents fail closed", async t => {
  const f = await fixture(t, base, "off");
  assert.equal((await f.send()).status, 403);
  await f.start(base, "enabled", "");
  assert.equal((await f.send()).status, 403);
  await f.start(base, "check");
  assert.equal((await f.send(scout, { body: command(scout, 1, "check"), token: jwt(scout, 1, "check") })).status, 403);
  for (const change of [{ tasks: [scout, { ...critic, worker: scout.worker }] },
    { tasks: [scout, { ...critic, id: scout.id }] }, { tasks: [{ ...scout, agent: "unknown" }] },
    { gateway: scout.worker }, { agenda: "elsewhere" }]) {
    await f.start({ ...base, packet: { ...packet, ...change } });
    assert.equal((await f.send()).status, 403);
  }
  const digest = id() + id();
  await f.start({ ...base, packet: { ...packet, digest } });
  assert.equal((await f.send(scout, {body:{...command(), digest}})).status, 403);
  await f.start({ ...base, revision: 2, agents: [{ ...base.agents[0], expiresAt: 1 }, base.agents[1]] });
  assert.equal((await f.send(scout, {body:command(scout, 2), token:jwt(scout, 2)})).status, 403);
  assert.deepEqual(f.calls, []);
});

test("one charge survives duplicates, cold restart, quota refusal, policy rotation and stop", async t => {
  const f = await fixture(t);
  f.reply = () => new Response("sensitive failure", { status: 429 });
  const token = jwt();
  const attempts = await Promise.all(Array.from({length:4}, () => f.send(scout, {token})));
  assert.deepEqual(attempts.map(a => a.status).sort(), [409,409,409,429]);
  await f.start(base);
  assert.equal((await f.send()).status, 409);
  await f.start({ ...base, revision: 2 });
  assert.equal((await f.send(scout, {body:command(scout, 2), token:jwt(scout, 2)})).status, 409);
  assert.equal((await f.send(critic)).status, 403);
  assert.equal((await f.control({action:"stop"})).status, 200);
  await f.start({ ...base, revision: 2 });
  assert.equal((await f.send(critic, {body:command(critic, 2), token:jwt(critic, 2)})).status, 403);
  await f.start(base);
  assert.equal((await f.send(critic)).status, 403);
  await f.start({ ...base, revision: 3 });
  const state = await f.status();
  assert.equal(state.total.micros, hold);
  assert.equal(state.total.throttled, 1);
  assert.equal((await f.ledger()).items[0].outcome,"throttled");
  assert.equal(state.agents[0].used.attempts, 1);
  assert.equal(f.calls.length, 1);
});

test("packet budgets and starts are bounded independently for the agent and team", async t => {
  const f = await fixture(t);
  let revision = 1;
  for (const limit of [{attempts:0}, {budgetMicros:hold-1}]) {
    for (const change of [limit, {agents:[{...base.agents[0], ...limit}, base.agents[1]]}]) {
      await f.start({ ...base, ...change, revision });
      assert.equal((await f.send(scout, {body:command(scout, revision), token:jwt(scout, revision)})).status, 429);
      revision++;
    }
  }
  assert.equal((await f.status()).total.attempts, 0);
  assert.deepEqual(f.calls, []);
});

test("aggregate reservation blocks a competing actor, stop suppresses late advice", async t => {
  const f = await fixture(t, { ...base, concurrent: 1 });
  const pause = Promise.withResolvers(), entered = Promise.withResolvers();
  f.reply = async () => { entered.resolve(); await pause.promise; return ok(); };
  const active = f.send();
  await entered.promise;
  try {
    assert.equal((await f.send(critic)).status, 429);
    assert.equal((await f.status()).active, 1);
    assert.equal((await f.ledger()).items[0].outcome,"reserved");
    assert.equal((await f.control({action:"stop"})).status, 200);
  } finally { pause.resolve(); }
  assert.equal((await active).status, 403);
  const state = await f.status();
  assert.equal(state.total.micros, hold);
  assert.equal(state.total.ok, 0);
  assert.equal((await f.ledger()).items[0].outcome,"withdrawn");
  assert.equal(f.calls.length, 1);
});
