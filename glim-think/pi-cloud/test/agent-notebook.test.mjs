// Three real service bindings, local D1 and Pi's SQLite DO. No Access session,
// model, container, clock service or external HTTP. Only the callers are fixtures.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash, randomBytes, randomUUID } from "node:crypto";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { build } from "esbuild";
import { convertV4MiniflareOptions, Miniflare, Response } from "miniflare";
import { DatabaseSync } from "node:sqlite";
import { bundleCaller } from "../pilot/build.mjs";
import { callers, pins, board } from "../pilot/plan.mjs";
import { phases } from "../tools/pilotSpec.ts";

const sha = data => createHash("sha256").update(data).digest("hex");
const url = "https://rhizo.internal/notebook";
const headers = { "Content-Type": "application/json" };
const source = { kind: "elastic", element: "Ni", recordId: "fixture-1" };
const plan = { kind: "elastic", maxErrorGPa: 2 };
const write = (action, work, version, fields = {}) => ({ action, work, version, requestId: randomUUID(), ...fields });

// Only the test worker can seed synthetic records. Glim's production named
// entrypoint is read-only, and all queries use the same D1 database.
const seed = `
  import { ensureAgendaSchema } from "../../src/agenda";
  import { syncKnowledgeLibraryFromLedger } from "../../src/knowledge/library";
  import { importPublicResearchActivity } from "../../src/workspace/researchActivity";
  export default { async fetch(request, env) {
    if (request.method === "POST") {
      await importPublicResearchActivity(env, await request.json());
    } else {
      await ensureAgendaSchema(env);
      await env.LEDGER.prepare("INSERT INTO intelligence_tasks(task_id, title, domain, specialty, horizon, payload) VALUES('agenda:verification:ni:now','Fixture','verification','verification','now','{}')").run();
      await env.LEDGER.prepare("INSERT INTO intelligence_tasks(task_id, title, domain, specialty, horizon, payload) VALUES('agenda:verification:cu:now','Fixture','verification','verification','now','{}')").run();
      await syncKnowledgeLibraryFromLedger(env);
    }
    return new Response("ok");
  }};
`;

async function bundle(contents) {
  const result = await build({ stdin: { contents, resolveDir: join(import.meta.dirname, "../src") },
    platform: "browser", conditions: ["workerd","worker"], format: "esm", target: "esnext",
    bundle: true, write: false, external: ["cloudflare:*","node:*"] });
  return result.outputFiles[0].text;
}

// After both dry runs, NOTEBOOK_BUNDLES=1 also checks the actual named
// exports, bundled dependencies and compatibility settings on both sides.
const packaged = process.env.NOTEBOOK_BUNDLES === "1";
// Optional cross-language acceptance uses Glim's full public GET handler
// and the named private entrypoint against the same synthetic D1.
const panelCli = process.env.PANEL_CLI === "1";
async function publicWorker() {
  const result = await build({ entryPoints: [join(import.meta.dirname, "../../src/server.ts")],
    bundle: true, write: false, minify: true, format: "esm", platform: "browser", target: "es2022",
    alias: { path: "node:path" }, conditions: ["workerd", "worker", "browser"],
    external: ["node:*", "cloudflare:*", "workerd:*"],
    banner: { js: 'import {createRequire} from "node:module"; const require=createRequire("/fixture.mjs");' } });
  return result.outputFiles[0].text;
}
const [pi, glim, seeder, client] = await Promise.all([
    packaged ? readFile(join(import.meta.dirname, "../.wrangler/dry/worker.js"), "utf8") :
      bundle('export * from "./worker"; export { default } from "./worker";'),
    packaged ? readFile(join(import.meta.dirname, "../../.wrangler/ci-build/server.js"), "utf8") :
      panelCli ? publicWorker() : bundle('export { AgendaEvidence } from "../../src/workspace/agendaEvidence";'),
    bundle(seed),
    bundle(`import { agentRequest } from "./agentClient";
      import { reviewInbox } from "../tools/reviewInbox";
      import { reviewCorrection } from "../tools/reviewCorrection";
      import { reviewTrail } from "../tools/reviewTrail";
      import { correctionBoard } from "../tools/correctionBoard";
      export default { async fetch(request, env) {
        if (request.headers.has("X-Fixture-Inbox")) {
          const headers = { "cache-control": "private, no-store" };
          const calls = [];
          const binding = { async fetch(url, options) {
            calls.push(JSON.parse(options.body).action);
            const response = await env.NOTEBOOK.fetch(url, options);
            if (request.headers.has("X-Fixture-Drop") && response.ok) throw Error("lost");
            return response;
          } };
          try {
            const { after, notice, trail, method, input } = await request.json();
            if (["study","reviewHandoff","scan","mine","follow","compare","assess","resume","submit","affected","acknowledge","task","tasks"].includes(method)) {
              const board = correctionBoard(binding, env.GRANT);
              const reply = await board[method](input, after);
              return Response.json({ ...reply, calls }, { headers });
            }
            const result = trail ? await reviewTrail(binding, env.GRANT, trail) :
              notice ? await reviewCorrection(binding, env.GRANT, notice) :
              await reviewInbox(binding, env.GRANT, after);
            return Response.json({ ...result, calls }, { headers });
          } catch { return Response.json({ calls }, { status: 503, headers }); }
        }
        if (request.headers.has("X-Fixture-Lost")) {
          const response = await agentRequest(env.NOTEBOOK, env.GRANT, await request.json());
          if (!response.ok) return response;
          return Response.json({ lost: true }, { status: 503, headers: { "cache-control": "no-store" } });
        }
        if (!request.headers.has("X-Fixture-Raw")) return agentRequest(env.NOTEBOOK, env.GRANT, await request.json());
        // Exercise the server's own guards independently of the client.
        const outbound = new Request(request);
        if (!outbound.headers.has("Authorization")) outbound.headers.set("Authorization", "Bearer " + env.GRANT);
        if (request.headers.has("X-Fixture-Origin")) outbound.headers.set("Origin", "https://fixture.invalid");
        return env.NOTEBOOK.fetch(outbound);
      }}`),
]);

// Test-only wrapper. Throw inside the real SQLite transaction after all three
// writes are visible, before commit. An unrelated 503 cannot satisfy the test.
const interrupt = `
  const perform = PiChat.prototype.agentWork;
  PiChat.prototype.agentWork = async function (...args) {
    const db = this.ctx.storage, transact = db.transactionSync.bind(db);
    const failure = new Error("synthetic failure");
    db.transactionSync = callback => transact(() => {
      const response = callback();
      if (response.ok && [...db.kv.list({prefix:"event:"})].some(([, e]) => e.action === "sensitivity")) throw failure;
      if (response.ok && [...db.kv.list({prefix:"recheck:"})].some(([, e]) => e.step === "complete")) throw failure;
      if (response.ok && [...db.kv.list({prefix:"impact-seen:", limit:1})].length) throw failure;
      if (response.ok && [...db.kv.list({prefix:"disagreement:"})].length === 1 &&
          [...db.kv.list({prefix:"event:"})].some(([, e]) => e.action === "disagree")) throw failure;
      if (response.ok && [...db.kv.list({prefix:"receipt:"})].length === 3 &&
          [...db.kv.list({prefix:"review:"})][0]?.[1].state === "reviewed" &&
          [...db.kv.list({prefix:"event:"})].at(-1)?.[1].action === "finish") throw failure;
      return response;
    });
    try { return await perform.apply(this, args); }
    catch (error) {
      if (error !== failure) throw error;
      return Response.json({ interrupted: true }, { status:503, headers: { "cache-control":"no-store" } });
    } finally { db.transactionSync = transact; }
  };
`;

async function boot(t, liveScenario = false, omitSelector = false, migrations = []) {
  const resourcePersistencePath = await mkdtemp(join(tmpdir(), "agent-review-"));
  const outbound = [];
  const base = { modules: true, compatibilityDate: "2026-12-01", outboundService(req) {
    outbound.push(new URL(req.url).origin);
    return new Response(null, { status: 403 });
  } };
  const fixture = () => randomBytes(32).toString("hex");
  const replacement = fixture(), visitor = fixture(), referee = fixture();
  let scout = fixture(), critic = fixture(), evidence = fixture();
  const pilotWorkers = liveScenario ? await Promise.all(callers.map(async c => ({
    ...base, name: c.name, script: await bundleCaller(c.agent),
    bindings: { REVIEW_GRANT: c.agent === "scout" ? scout : critic },
    serviceBindings: { REVIEWS: { name: "pilot", entrypoint: c.binding.entrypoint,
      ...(omitSelector ? {} : { props: c.binding.props }) } },
    workflowExports: { PanelReview: { name: c.workflow } },
  }))) : [];
  if (liveScenario) pilotWorkers.push({ ...base, name: "invoker", script: "export default {}",
    workflows: Object.fromEntries(callers.map(c => [c.agent,
      { name: c.workflow, className: "PanelReview", scriptName: c.name }])) });
  const caller = (agent, capability, team = "fixture") => ({
    ...base, name: agent, script: client, bindings: { GRANT: capability },
    serviceBindings: { NOTEBOOK: { name: "pilot", entrypoint: "AgentNotebook", props: { team, agent } } },
  });
  function start({ elapsed = 0, offline = false, disabled = false, revoke = false, rotate = false, freshPilot = false, onHead, legacy,
      fault = false, duplicate = false, swap = false, scope = "agenda-review-v1", policy = { kind: "indexed" } } = {}) {
    if (swap) [scout, critic] = [critic, scout];
    if (freshPilot) {
      scout = fixture();
      critic = fixture();
      evidence = fixture();
      for (const { name, agent } of callers)
        pilotWorkers.find(w => w.name === name).bindings.REVIEW_GRANT = agent === "scout" ? scout : critic;
    }
    const script = (elapsed ? "const realNow = Date.now; Date.now = () => realNow() + " + elapsed + ";\n" : "") +
      pi + (fault ? interrupt : "") + (legacy ? `
        // Fixture for a stored archive-only review written before the bridge.
        const perform = PiChat.prototype.agentWork;
        PiChat.prototype.agentWork = async function (...args) {
          const row = ${JSON.stringify(legacy)}, db = this.ctx.storage.kv;
          if (!db.get("review:" + row.work)) {
            db.put("review:" + row.work, row);
            db.put("event:" + row.work + ":0000000000000001", {
              actor: row.proposedBy, action: "propose", version: 1, at: Date.now()
            });
          }
          return perform.apply(this, args);
        };
      ` : "");
    const active = rotate ? replacement : scout;
    const agents = [{ agent: "critic", sha256: sha(critic) }];
    if (!liveScenario) agents.push({ agent: "visitor", sha256: sha(visitor) }, { agent: "referee", sha256: sha(referee) });
    if (!revoke) agents.push({ agent: "scout", sha256: sha(duplicate ? critic : active) });
    const ledgerBinding = { name: "glim", entrypoint: "AgendaEvidence", props: { scope } };
    return new Miniflare(convertV4MiniflareOptions({ cf: false, resourcePersistencePath, workers: [
      ...pilotWorkers,
      ...(liveScenario ? [{ ...caller("scout", scout, board), name: "audit" }] : []),
      caller("scout", active), caller("critic", critic), caller("unknown", critic), caller("visitor", visitor, "other"),
      ...(!liveScenario ? [caller("referee", referee)] : []),
      { ...caller("scout", critic), name: "copy" }, { ...caller("scout", scout), name: "former" },
      ...["ledger-copy","ledger-authorized"].map(name => ({ ...base, name,
        bindings: { GRANT: name === "ledger-copy" ? critic : evidence }, script: `export default { fetch(request, env) {
        return env.READ.fetch("https://rhizo.internal/agenda/evidence", {method:"POST",
          headers:{"Content-Type":"application/json", Authorization:"Bearer " + env.GRANT},body:request.body});
      }}`, serviceBindings: { READ: { name:"glim", entrypoint:"AgendaEvidence", props:{scope:"agenda-review-v1"} } } })),
      { ...base, name: "pilot", script, durableObjects: { PI: { className: "PiChat", useSQLite: true } },
        bindings: disabled ? {} : { AGENT_NOTEBOOK: JSON.stringify({ team: liveScenario ? board : "fixture", agents }), AGENDA_EVIDENCE_GRANT: evidence },
        serviceBindings: { AGENDA_EVIDENCE: onHead ? "barrier" : ledgerBinding } },
      // Hold a real, completed Glim read while another writer commits.
      ...(onHead ? [{ ...base, name: "barrier", serviceBindings: {
        READ: ledgerBinding, WAIT: async () => { await onHead(); return new Response(null); },
      }, script: `export default { async fetch(req, env) {
        const {kind} = await req.clone().json();
        const result = await env.READ.fetch(req);
        const body = await result.arrayBuffer();
        if (kind === "head" || kind === "panel") await env.WAIT.fetch("https://fixture.invalid/");
        return new Response(body, result);
      }}` }] : []),
      { ...base, name: "seeder", script: seeder, d1Databases: { LEDGER: "fixture-ledger" } },
      { ...base, name: "glim", script: glim, d1Databases: { LEDGER: "fixture-ledger" },
        compatibilityDate: "2026-04-25", compatibilityFlags: ["nodejs_compat"],
        bindings: offline ? {} : { RHIZO_AGENDA_EVIDENCE_SHA256: sha(evidence),
          ...(policy && { RHIZO_AGENDA_EVIDENCE_POLICY: JSON.stringify(policy) }) } },
    ] }));
  }
  let runtime = start(liveScenario ? { policy: pins } : {});
  t.after(async () => {
    await runtime.dispose();
    await rm(resourcePersistencePath, { recursive: true, force: true });
    assert.deepEqual(outbound, []);
  });
  const db = () => runtime.getD1Database("LEDGER", "glim");
  const ledger = await db();
  // Ask SQLite to split the checked-in DDL, including multi-statement triggers.
  const schema = new DatabaseSync(":memory:");
  for (const file of ["schema.bootstrap.sql", ...migrations, "migrations/0021_public_research_activity.sql"]) {
    const sql = await readFile(join(import.meta.dirname, "../..", file), "utf8");
    schema.exec(sql);
  }
  const statements = schema.prepare("SELECT sql FROM sqlite_schema WHERE sql IS NOT NULL AND name NOT LIKE 'sqlite_%' ORDER BY rowid").all();
  schema.close();
  await ledger.batch(statements.map(s => ledger.prepare(s.sql)));
  await ledger.prepare(`INSERT INTO records
    (record_id,element,potential_id,property,reference,predicted,unit,provenance,timestamp)
    VALUES ('fixture-1','Ni','1986--Foiles-S-M--Ni--LAMMPS--ipr1','C44',124.7,127.636559617416,'GPa','{"private":"DO-NOT-PROJECT"}','2026-01-01'),
           ('fixture-cu','Cu','2001--Mishin-Y--Cu-1--LAMMPS--ipr1','C12',121.4,122.604214854317,'GPa','{"private":"DO-NOT-PROJECT"}','2026-01-01'),
           ('wrong-unit','Ni','synthetic','C44',120,117,'eV','{}','2026-01-01')`).run();
  const setup = await (await runtime.getWorker("seeder")).fetch("https://fixture.invalid/");
  assert.equal(await setup.text(), "ok");
  async function post(agent, cmd, expected = 200, extra = {}) {
    const response = await (await runtime.getWorker(agent)).fetch(url, {
      method: "POST", headers: { ...headers, ...(Object.keys(extra).length && { "X-Fixture-Raw": "1" }), ...extra },
      body: JSON.stringify(cmd),
    });
    const body = await response.text();
    for (const value of [scout, critic, replacement, evidence, visitor, referee])
      assert.ok(!body.includes(value) && !body.includes(sha(value)), "response contained authorization material");
    assert.ok([expected].flat().includes(response.status), response.status + " " + agent + " " + cmd.action + " " + body.slice(0,160));
    assert.match(response.headers.get("cache-control") ?? "", /no-store/, JSON.stringify(Object.keys(extra)) + " " + body.slice(0,80));
    assert.doesNotMatch(body, /DO-NOT-PROJECT/);
    return JSON.parse(body);
  }
  const inbox = (agent, after, status) => post(agent, { after }, status, { "X-Fixture-Inbox": "1" });
  const compare = (agent, notice, status) => post(agent, { notice }, status, { "X-Fixture-Inbox": "1" });
  const trail = (agent, trail, status) => post(agent, { trail }, status, { "X-Fixture-Inbox": "1" });
  const boardStep = (agent, method, input, { after, status, drop } = {}) => post(agent,
    { method, input, after }, status, { "X-Fixture-Inbox": "1", ...(drop && { "X-Fixture-Drop": "1" }) });
  return { post, db, inbox, compare, trail, boardStep, async restart(options) { await runtime.dispose(); runtime = start(options); },
    async invoke(agent, id, params = {}) {
      const workflows = await runtime.getBindings("invoker");
      const instance = await workflows[agent].create({ id, params });
      for (let n = 0; n < 150; n++) {
        const state = await instance.status();
        if (["complete", "errored"].includes(state.status)) return state;
        await new Promise(resolve => setTimeout(resolve, 40));
      }
      throw Error("Pilot instance did not stop");
    },
    async teamRpc(command) {
      const ns = await runtime.getDurableObjectNamespace("PI", "pilot");
      return (await ns.get(ns.idFromName("agent-notebook:v1:fixture"))
        .agentWork({ team: "fixture", agent: "scout" }, command)).status;
    },
    async operatorRpc(command) {
      const ns = await runtime.getDurableObjectNamespace("PI", "pilot");
      const chat = ns.get(ns.idFromName(sha("fixture-operator")));
      return chat.agentWork({ team: "fixture", agent: "scout" }, new Request(url, {
        method: "POST", headers: { ...headers, Authorization: "Bearer " + scout }, body: JSON.stringify(command),
      }));
    },
    async detail(id) {
      const r = await (await runtime.getWorker("glim")).fetch("https://fixture.invalid/hypotheses/" + id);
      assert.equal(r.status, 200);
      return r.json();
    },
    async seedActivity(activity) {
      const response = await (await runtime.getWorker("seeder")).fetch("https://fixture.invalid/", {
        method: "POST", body: JSON.stringify(activity),
      });
      assert.equal(await response.text(), "ok");
    },
  };
}

test("cloud agents claim one Glim check, preserve its snapshot and fence writers", async t => {
  const { post, db, inbox } = await boot(t);
  const query = { kind: "elastic", element: "Ni" };
  const { items } = await post("scout", { action: "discover", query });
  assert.equal(items.length, 1);
  assert.equal(items[0].review, null);
  const [{ work, source: snapshot }] = items;
  assert.equal(work, sha(JSON.stringify(snapshot)));
  assert.equal(snapshot.taskId, "agenda:verification:ni:now");
  assert.equal(snapshot.agendaConcept, "agenda/agenda:verification:ni:now");
  assert.equal(snapshot.concept, "records/fixture-1");
  assert.equal(snapshot.evidenceId, "record:fixture-1");
  const submit = write("propose", work, undefined, { plan, query: source });
  await post("scout", submit);
  const race = await Promise.all(["scout","critic"].map(async agent => {
    const cmd = write("claim", work, 1);
    return { agent, cmd, result: await post(agent, cmd, [200,409]) };
  }));
  const winner = race.find(r => r.result.version === 2);
  const loser = race.find(r => r.result.error);
  assert.ok(winner && loser);
  const open = (await post(loser.agent, { action: "discover", query })).items[0].review;
  assert.equal(open.owner, "agent:" + winner.agent);
  assert.equal(open.claimable, false);
  const owner = { claimId: winner.cmd.requestId };
  await post(loser.agent, write("finish", work, 2, owner), 409);
  await post(loser.agent, write("message", work, 2, { text: "Check the units." }));
  await post(winner.agent, write("finish", work, 2, owner), 409);
  await post(winner.agent, write("block", work, 3, { ...owner, text: "Needs a second reading." }));
  assert.deepEqual((await inbox(loser.agent)).notices,
    [{ work, version: 4, evidence: snapshot.evidenceId, reason: "blocked" }]);
  const claim = write("claim", work, 4);
  await post(loser.agent, claim);
  await (await db()).prepare("UPDATE records SET predicted=121 WHERE record_id='fixture-1'").run();
  await post(winner.agent, write("finish", work, 5, owner), 409);
  const finish = write("finish", work, 5, { claimId: claim.requestId });
  await post(loser.agent, finish);
  assert.equal((await post(loser.agent, finish)).duplicate, true);
  assert.equal((await post("scout", submit)).duplicate, true);
  const row = await post("scout", { action: "read", work });
  assert.equal(row.version, 6);
  assert.deepEqual(row.source, snapshot);
  assert.deepEqual(row.outcome, { kind: "record_arithmetic",
    absoluteErrorGPa: Math.abs(127.636559617416 - 124.7), withinProposedLimit: false });
  assert.equal(row.state, "reviewed");
  assert.deepEqual(row.events.map(e => e.version), [1,2,3,4,5,6]);
  const { publicBenchmark } = await post("critic", { action: "brief", work });
  assert.equal(sha(publicBenchmark), "df1c99f69b46315fb494f3b56d3fa20fd8576b97e1463465174a27a1367a3efb");
  assert.equal(await (await db()).prepare("SELECT status FROM intelligence_tasks").first("status"), "queued");
});

test("copied service selectors confer no authority, including through direct object calls", async t => {
  const { post, teamRpc } = await boot(t);
  const { work } = (await post("scout", { action: "discover", query: source })).items[0];
  await post("scout", write("propose", work, undefined, { query: source, plan }));
  const first = write("claim", work, 1);
  await post("scout", first);
  const finish = write("finish", work, 2, { claimId: first.requestId });
  await post("copy", finish, 403);
  await post("copy", { action: "read", work }, 403);
  await post("ledger-copy", source, 403);
  assert.equal(await teamRpc({ action: "list" }), 403);
  const row = await post("critic", { action: "read", work });
  assert.equal(row.state, "claimed");
  assert.equal(row.version, 2);
});

test("revocation releases the stale claim before expiry and a replacement cannot inherit it", async t => {
  const { post, restart, inbox } = await boot(t);
  const { work } = (await post("scout", { action: "discover", query: source })).items[0];
  await post("scout", write("propose", work, undefined, { query: source, plan }));
  const first = write("claim", work, 1);
  await post("scout", first);
  const delayed = write("finish", work, 2, { claimId: first.requestId });
  await restart({ revoke: true });
  await post("scout", delayed, 403);
  const status = (await post("critic", { action: "list" })).items[0];
  assert.equal((await inbox("critic")).notices[0].reason, "reclaim");
  await restart({ rotate: true });
  await post("former", delayed, 403);
  await post("former", { action: "read", work }, 403);
  assert.deepEqual((await post("scout", { action:"related", match:{ mine:true } })).items, []);
  await post("scout", first, 409);
  await post("scout", delayed, 409);
  assert.ok(status.revoked && status.claimable && !status.expired);
  const next = write("claim", work, 2);
  await post("critic", next);
  await post("scout", { ...delayed, version: 3, claimId: next.requestId }, 409);
  await post("critic", write("finish", work, 3, { claimId: next.requestId }));
  await restart({ duplicate: true });
  await post("critic", { action: "list" }, 403);
});

test("transaction rollback and lost acknowledgements survive separate cold restarts", async t => {
  const { post, restart } = await boot(t);
  const { work } = (await post("scout", { action: "discover", query: source })).items[0];
  await post("scout", write("propose", work, undefined, { query: source, plan }));
  const claim = write("claim", work, 1);
  await post("critic", claim);
  const finish = write("finish", work, 2, { claimId: claim.requestId });
  await restart({ fault: true });
  assert.deepEqual(await post("critic", finish, 503), { interrupted: true });
  await restart();
  const recovered = await post("scout", { action: "read", work });
  assert.equal(recovered.lease.owner, "agent:critic");
  assert.equal(recovered.version, 2);
  assert.equal(recovered.events.length, 2);
  assert.equal(recovered.outcome, undefined);
  assert.deepEqual(await post("critic", finish, 503, { "X-Fixture-Lost": "1" }), { lost: true });
  await restart({ offline: true });
  assert.deepEqual(await post("critic", finish), { work, version: 3, duplicate: true });
  const result = await post("scout", { action: "read", work });
  assert.deepEqual(result.events.map(e => e.action), ["propose", "claim", "finish"]);
  assert.equal(result.state, "reviewed");
});

// Pinned excerpts survive a later Library correction or a shallow checkout.
// A full clone independently checks the quoted lines against the Git objects.
const revision = "24682f68878eac7fcc913efa0e2a9c3c0d81c0e9";
const excerpts = [
  ["docs/analysis/z1-union-anchor-economics.md", 5, 8, "no DFT was run"],
  ["docs/analysis/z1-union-anchor-economics.md", 39, 43, "| All analyzable paths (primary) | **29/30** | 111/120 | **558** | **154** | **72.4%** | **3.6×** |"],
  ["lit-review/savings-active-learning.md", 61, 61, "measured 154 shared vs 558 naive evaluations (72.4% fewer on a 29-path panel)"],
  ["lit-review/savings-path-sampling-algorithms.md", 60, 60, "a measured 72.4% baseline"],
  ["lit-review/savings-dft-systems.md", 69, 69, "union anchors cut it again 3.62× across models (our 154 vs 558 measurement)"],
  ["lit-review/savings-dft-systems.md", 70, 70, "this directly compounds with our 72.4% union-anchor saving"],
  ["lit-review/savings-dft-systems.md", 72, 72, "Our measured 154 shared vs 558 naive evaluations (72.4% fewer; 3.62×)"],
  ["lit-review/savings-dft-systems.md", 72, 72, "≈ 27–72× total reduction in barrier-library DFT cost"],
];
function libraryFixture() {
  assert.equal(sha(JSON.stringify([revision, excerpts])), "4ddfac51c3df95a439c4de98f278b2fcdd02a232bd9da589bcc85c3dc726c8df");
  const shallow = spawnSync("git", ["rev-parse", "--is-shallow-repository"], { encoding: "utf8" });
  const available = spawnSync("git", ["--no-lazy-fetch", "cat-file", "-e", revision]).status === 0;
  if (shallow.stdout?.trim() === "false") assert.ok(available, "missing pinned revision in full checkout");
  const sources = excerpts.map(([file, first, last, quote]) => {
    if (available) {
      const obj = spawnSync("git", ["--no-lazy-fetch", "cat-file", "blob", revision + ":" + file], { encoding: "utf8" });
      assert.equal(obj.status, 0);
      assert.ok(obj.stdout.split("\n").slice(first - 1, last).join("\n").includes(quote));
    }
    return { label: file.split("/").at(-1) + " L" + first,
      url: "https://github.com/alexwelcing/lupine-rhizo/blob/" + revision + "/" + file + "#L" + first + "-L" + last };
  });
  return {
    schema: "lupine.public_research_activity.v1", id: "fixture-162", activityId: "fixture-library",
    evidenceKind: "archived_analysis", state: "completed", verification: "pending",
    title: "Synthetic review of Library evaluation-count wording",
    summary: "Compare the panel's evaluation counts with the claims in three articles.",
    observedAt: "2026-01-01T00:00:00.000Z", reviewedAt: "2026-01-02T00:00:00.000Z",
    datasets: [], findings: excerpts.map(([, , , quote]) => quote), limitations: ["Public excerpts only."],
    nextStep: "Check the baseline and scope.", sources, hashes: [], repositoryLinks: [], releaseLinks: [],
    supersedes: null, correctionReason: null,
  };
}

test("issue 162: resume after workerd restart, reject late owner and preserve private review", async t => {
  const { post, db, inbox, compare, seedActivity, restart } = await boot(t);
  const fixture = libraryFixture();
  await seedActivity(fixture);
  const query = { kind: "activity", id: fixture.id };
  const { items: [{ work, source: pinned }] } = await post("scout", { action: "discover", query: { kind: "activity" } });
  assert.equal(work, sha(JSON.stringify(pinned)));
  assert.equal(pinned.archiveSha256, sha(JSON.stringify(fixture)));
  const proposal = write("propose", work, undefined, { query, plan: { kind: "activity",
    hypothesis: "The three measured claims overstate the primary analysis.",
    falsifier: "Reject if the source reports actual timed DFT runs.", cites: [0,1,2,3,6] } });
  await post("scout", proposal);
  const first = write("claim", work, 1);
  await post("scout", first);
  await post("scout", write("progress", work, 2, { claimId: first.requestId, cites: [0,2,3,6],
    text: "Private draft. The three articles use measurement language. Check the arithmetic." }));
  await post("scout", write("handoff", work, 3, { claimId: first.requestId, cites: [1],
    text: "Check the four-model baseline and nearby cost claims." }));
  // Choose a synthetic digest that sorts after its prerequisite so a later
  // inbox cursor can force a lookup outside the current page.
  await (await db()).prepare("UPDATE records SET predicted=125 WHERE record_id='fixture-1'").run();
  const linked = (await post("scout", { action: "discover", query: source })).items[0].work;
  assert.ok(linked > work);
  await post("scout", write("propose", linked, undefined, { query: source, plan, dependsOn: work }));
  await post("critic", write("claim", linked, 1), 409);
  await restart();

  // No first agent session or conversation is used to find and resume work.
  const received = await inbox("critic");
  assert.deepEqual(received.notices, [{ work, version: 4, evidence: fixture.id, reason: "handoff" }]);
  assert.deepEqual(received.calls, ["list", "updates"]);
  assert.deepEqual(await inbox("copy", undefined, 503), { calls: ["list"] });
  const board = await post("critic", { action: "list" });
  const ready = board.items.filter(item => item.claimable);
  assert.equal(ready.length, 1);
  const id = ready[0].work;
  const resumed = await post("critic", { action: "read", work: id });
  assert.equal(resumed.state, "available");
  assert.deepEqual(resumed.events.map(e => e.action), ["propose","claim","progress","handoff"]);
  assert.ok(resumed.events.every(e => e.actor === "agent:scout"));
  const second = write("claim", id, resumed.version);
  await post("critic", second);
  const { findings, sources } = resumed.source.activity;
  assert.equal(sha(JSON.stringify(resumed.source)), id);
  assert.equal(findings[0], "no DFT was run");
  const [, baseline, shared] = findings[1].match(/111\/120 \| \*\*(\d+)\*\* \| \*\*(\d+)\*\*/);
  const projected = (100 * (1 - Number(shared) / Number(baseline))).toFixed(4);
  assert.equal(projected, "72.4014");
  assert.match(findings[4], /measurement/);
  assert.match(findings[5], /compounds/);
  assert.match(findings[7], /27–72× total reduction/);
  assert.ok(sources.slice(4).every(s => s.url.includes("savings-dft-systems.md#L")));
  const review = { finding: projected + "% projected evaluation-count reduction versus separate model runs. " +
    "No measured time or cost. The 27–72× compounded cost multiplier needs separate evidence.", cites: [0,1,4,5,6,7] };
  const late = write("finish", id, 5, { claimId: first.requestId, review });
  await post("scout", late, 409);
  await post("scout", { ...late, claimId: second.requestId }, 409);
  assert.equal((await post("critic", { action: "read", work: id })).lease.owner, "agent:critic");
  const finish = write("finish", id, 5, { claimId: second.requestId, review });
  await post("critic", { ...finish, review: { ...review, cites: [11] } }, 400);
  await post("critic", finish);
  await post("scout", late, 409);
  assert.deepEqual(await post("scout", proposal), { work, version: 1, duplicate: true });
  await post("scout", { ...proposal, plan: { ...proposal.plan, hypothesis: "Replace original" } }, 409);
  const result = await post("scout", { action: "read", work });
  assert.equal(result.events.length, 6);
  assert.equal(result.events.at(-1).actor, "agent:critic");
  assert.deepEqual(result.plan, proposal.plan);
  assert.deepEqual(result.outcome, { kind: "agent_review", ...review });
  assert.deepEqual(await post("critic", { action: "brief", work }), { publicActivity: fixture });
  const saved = await (await db()).prepare("SELECT payload FROM public_research_activity").all();
  assert.deepEqual(saved.results.map(row => JSON.parse(row.payload)), [fixture]);
  const check = write("claim", linked, 1);
  await post("critic", check);
  await post("critic", write("handoff", linked, 2, { claimId: check.requestId, text: "Private check in progress." }));
  assert.equal((await inbox("scout")).notices[0].reason, "handoff");
  const updates = { action: "updates", work };
  assert.deepEqual(await post("critic", updates), { work, status: "current" });
  await post("critic", { action: "updates", work: linked }, 400);
  // Two corrections followed by unrelated activity push the new head beyond
  // the recent feed. The old review must stay inspectable and immutable.
  const corrected = { ...fixture, id: "fixture-162-v2", supersedes: fixture.id,
    reviewedAt: "2026-01-03T00:00:00.000Z", correctionReason: "Clarify projected evaluation counts." };
  await seedActivity(corrected);
  const previousHead = (await post("critic", updates)).head;
  const oldNotice = (await inbox("critic")).notices.find(n => n.work === linked);
  const latest = { ...corrected, id: "fixture-162-v3", supersedes: corrected.id,
    reviewedAt: "2026-01-04T00:00:00.000Z", correctionReason: "State the denominator and scope.",
    findings: ["The projection covers 29 analyzable paths. No DFT execution was timed."] };
  await seedActivity(latest);
  for (let n = 0; n < 6; n++) await seedActivity({ ...fixture, activityId: "other-" + n, id: "other-" + n,
    observedAt: "2026-01-02T00:00:00.000Z" });
  await restart();
  const recent = await post("scout", { action: "discover", query: { kind: "activity" } });
  assert.ok(!recent.items.some(i => i.source.activity.id === latest.id));
  const alert = await post("scout", updates);
  assert.equal(alert.status, "superseded");
  const outdated = write("revisit", previousHead.work, undefined,
    { revisits: { work, version: result.version }, plan: proposal.plan });
  assert.equal((await post("critic", outdated, 409)).error, "source_changed");
  await post("scout", { action: "read", work: previousHead.work }, 404);
  assert.equal(alert.review, null);
  assert.deepEqual(alert.head.source.activity, latest);
  assert.equal(alert.head.source.archiveSha256, sha(JSON.stringify(latest)));
  assert.ok(alert.citable);
  const changed = await inbox("scout");
  assert.deepEqual(await compare("scout", oldNotice), { status:"refresh", calls:["updates"] });
  assert.deepEqual(changed.calls, ["list", "updates"]);
  assert.equal(changed.notices.length, 2);
  assert.ok(changed.notices.every(n => n.reason === "superseded" && n.affected === work &&
    n.replacement === alert.head.work && n.existing === null));
  assert.ok(changed.notices.some(n => n.work === linked));
  const later = await inbox("scout", work);
  assert.deepEqual(later.calls, ["list", "read", "updates"]);
  assert.deepEqual(later.notices, changed.notices.filter(n => n.work === linked));
  const [affected] = later.notices;
  assert.equal(affected.version, 3);
  const impact = await compare("scout", affected);
  assert.deepEqual(impact.calls, ["updates","brief"]);
  assert.deepEqual(impact.revisits, { work, version:6 });
  assert.equal(impact.to.work, alert.head.work);
  assert.equal(impact.from.archiveSha256, pinned.archiveSha256);
  assert.equal(impact.to.archiveSha256, alert.head.source.archiveSha256);
  assert.equal(impact.supersedes, corrected.id);
  assert.equal(impact.to.verification, "pending");
  assert.notEqual(impact.supersedes, impact.from.id);
  assert.equal(impact.next, "propose");
  assert.doesNotMatch(JSON.stringify(impact), /Private|critic|scout|claimId|agent_review/);
  assert.deepEqual(await compare("copy", affected, 503), { calls:["updates"] });
  assert.deepEqual(await compare("critic", { ...affected, affectedVersion: 0 }, 503), { calls:[] });
  assert.doesNotMatch(JSON.stringify(changed), /Private|critic|scout|scope|29 analyzable/);
  const follow = write("propose", alert.head.work, undefined, { dependsOn: work,
    query: { kind: "activity", id: latest.id }, plan: { ...proposal.plan, cites: [0, 1] } });
  await post("scout", follow);
  assert.equal((await post("critic", updates)).review.state, "proposed");
  const revised = await inbox("critic");
  assert.equal(revised.notices.find(n => n.work === alert.head.work).reason, "proposed");
  assert.equal(revised.notices.find(n => n.work === linked).existing, "proposed");
  assert.equal((await compare("scout", affected)).next, "open");
  assert.deepEqual(await post("critic", { action: "read", work }), result);
  assert.deepEqual(await post("critic", { action: "brief", work }), { publicActivity: fixture });
  await restart({ offline: true });
  await post("critic", updates, 503);
  const quiet = await inbox("scout");
  assert.deepEqual(await compare("scout", affected), { status:"unavailable", calls:["updates"] });
  assert.equal(quiet.notices.length, 3);
  assert.ok(quiet.notices.every(n => n.reason === "unavailable"));
  assert.deepEqual(quiet.calls, ["list", "updates", "updates"]);
  assert.deepEqual(await post("scout", { action: "read", work }), result);
  await restart();
  await seedActivity({ ...latest, id:"fixture-162-v4", supersedes:latest.id, sources:[],
    reviewedAt:"2026-01-05T00:00:00.000Z", correctionReason:"Synthetic removal of the citation list." });
  const uncitable = (await inbox("critic")).notices.find(n => n.work === linked);
  assert.equal((await compare("critic", uncitable)).next, "uncitable");
  t.diagnostic(JSON.stringify({ fixture: fixture.id, work, versions: result.events.map(e => [e.version, e.actor, e.action]),
    outcome: result.outcome, correction: latest.id, nextReview: alert.head.work, originalPreserved: true }));
});

// Exact public export records. In shallow or archive-only builds the two
// pinned hashes remain mandatory. A full checkout also checks both Git blobs.
async function panelRecords() {
  const rows = JSON.parse(await readFile(new URL("./fixtures/common-error.json", import.meta.url), "utf8"));
  const pins = [
    ["98c5187da7e8a076174947f3a5ce7493ed926884", "213c8f1da5a965942d1c4c0374563409b16995a76a2fe5a4b15641121d13649f"],
    ["a970109d9ce5f1603d0e7ef87fe9f9849c00bfee", "4f285911691c6ad5f20d5deb485cb7f565b853010611fdfe1b235cd84b41a292"],
  ];
  assert.equal(rows.length, pins.length);
  const full = spawnSync("git", ["rev-parse", "--is-shallow-repository"], { encoding:"utf8" }).stdout?.trim() === "false";
  for (const [i, [rev, hash]] of pins.entries()) {
    const blob = spawnSync("git", ["--no-lazy-fetch", "cat-file", "blob", rev + ":exports/research-activity/latest.json"],
      { encoding:"utf8" });
    assert.equal(sha(JSON.stringify(rows[i])), hash);
    if (full || blob.status === 0) {
      assert.equal(blob.status, 0);
      assert.deepEqual(JSON.parse(blob.stdout).items.find(r => r.id === rows[i].id), rows[i]);
    }
  }
  return rows;
}

test("a deep archived correction survives handoff without carrying claim, event or chat data", async t => {
  const { post, restart, seedActivity, db, boardStep } = await boot(t);
  const trail = (agent, input, status) => boardStep(agent, "follow", input, { status });
  const compare = (agent, input) => boardStep(agent, "compare", input);
  const [old, head] = await panelRecords();
  await seedActivity(old);
  const chain = [];
  for (let i = 0; i < 4; i++) {
    if (i) await (await db()).prepare("UPDATE records SET predicted=? WHERE record_id='fixture-1'").bind(120+i).run();
    const query = i ? source : { kind: "activity", id: old.id };
    const { work } = (await post("scout", { action: "discover", query })).items[0];
    const before = chain.at(-1);
    await post("scout", write("propose", work, undefined, { query, dependsOn: before, plan: i ? plan :
      { kind: "activity", hypothesis: "Synthetic private question.", falsifier: "A counterexample.", cites: [0] } }));
    chain.push(work);
    if (i < 3) {
      const claim = write("claim", work, 1);
      await post("scout", claim);
      await post("scout", write("finish", work, 2, { claimId: claim.requestId,
        review: i ? undefined : { finding: "Private interpretation.", cites: [0] } }));
    }
  }
  const [original, boundary, , top] = chain;
  assert.equal((await post("critic", { action: "read", work: top })).claimable, true);
  const start = await trail("scout", { work: top });
  assert.equal(start.status, "page");
  assert.deepEqual(start.items.map(r => r.work), chain.slice(1).reverse());
  assert.ok(start.items.every(r => r.freshness === "snapshot"));
  assert.deepEqual(start.next, { work: original, after: { work: boundary, version: 3 } });
  assert.deepEqual(start.calls, ["read","read","read"]);
  await seedActivity(head);
  await restart({ offline: true });
  assert.deepEqual(await trail("critic", start.next),
    { status: "unavailable", affected: original, calls: ["read","read","updates"] });
  await restart({ revoke: true });
  assert.deepEqual(await trail("scout", start.next, 503), { calls: ["read"] });
  assert.deepEqual(await trail("copy", start.next, 503), { calls: ["read"] });
  for (const tampered of [{ ...start.next, work: top }, { ...start.next, after: { work: boundary, version: 2 } }])
    assert.deepEqual(await trail("critic", tampered), { status: "refresh", affected: boundary, calls: ["read"] });
  const page = await trail("critic", start.next);
  assert.equal(page.next, null);
  assert.equal(page.items[0].freshness, "superseded");
  assert.equal(page.items[0].archiveSha256, pins.versions[0].sha256);
  assert.doesNotMatch(JSON.stringify([start,page]), /agent:|claimId|Private|question|events|hypothesis|finding|lease|sources/);
  const delta = await compare("critic", page.items[0].correction);
  assert.equal(delta.next, "propose");
  assert.equal(delta.to.archiveSha256, pins.versions[1].sha256);
  await post("critic", write("revisit", delta.to.work, undefined, { revisits: delta.revisits,
    plan: { kind: "activity", hypothesis: "Both panel means pass.", falsifier: "Either mean at or below half.", cites: [0] } }));
  const follow = await trail("critic", { work: delta.to.work });
  assert.equal(follow.next, null);
  assert.deepEqual(follow.items[0].revisits, { work: original, version: 3 });
  assert.equal(follow.items[0].freshness, "current");
  assert.equal((await trail("critic", start.next)).items[0].correction.existing, "proposed");
  assert.equal((await post("critic", { action: "read", work: original })).version, 3);
});

// Resolve a real Glim head read, delay delivery and commit a competing change.
// The competing request must run while the original decision is still pending.
async function raceHead(restart, decide, change) {
  const entered = Promise.withResolvers(), release = Promise.withResolvers();
  let calls = 0;
  await restart({ onHead: async () => {
    if (++calls === 1) { entered.resolve(); await release.promise; }
  } });
  const pending = decide();
  const timer = setTimeout(() => { entered.reject(Error("Missing Glim read")); release.resolve(); }, 10000);
  try {
    await Promise.race([entered.promise, pending.then(() => assert.fail("Decision bypassed Glim"))]);
    await change();
  } finally {
    release.resolve();
    clearTimeout(timer);
  }
  return { response: await pending, calls };
}

async function branchFixture(api, corrected) {
  const { post, db, seedActivity } = api;
  const [v1, v2] = await panelRecords();
  await seedActivity(v1);
  if (corrected) await seedActivity(v2);
  const query = { kind: "activity", id: corrected ? v2.id : v1.id };
  const { work, source: frozen } = (await post("scout", { action: "discover", query })).items[0];
  assert.equal(frozen.archiveSha256, pins.versions[Number(corrected)].sha256);
  await post("scout", write("propose", work, undefined, { query, plan: { kind: "activity",
    hypothesis: "The panel mean may exceed half.", falsifier: "A mean at or below half.", cites: [0] } }));
  const claim = async id => {
    const command = write("claim", id, 1);
    await post("scout", command);
    return write("finish", id, 2, { claimId: command.requestId });
  };
  await post("scout", { ...await claim(work), review: { finding: "Synthetic reading of the panel means.", cites: [0] } });
  const original = await post("critic", { action: "read", work });
  const branch = async (dependsOn, n) => {
    await (await db()).prepare("UPDATE records SET predicted=? WHERE record_id='fixture-1'").bind(120 + n).run();
    const { work: id } = (await post("scout", { action: "discover", query: source })).items[0];
    await post("scout", write("propose", id, undefined, { query: source, plan, dependsOn }));
    return id;
  };
  const mid = await branch(work, 1);
  await post("scout", await claim(mid));
  const parent = await branch(mid, 2);
  await post("scout", await claim(parent));
  const leaf = await branch(parent, 3);
  const finish = await claim(leaf);
  const sibling = await branch(parent, 4);
  const separate = await branch(undefined, 5);
  return { work, mid, parent, leaf, finish, sibling, separate, claim, original, v2, branch };
}

// Advance even on empty and incomplete pages. Persist the input cursor for
// retry, and require a strictly advancing position for the next step.
async function impacts({ boardStep }, agent = "critic") {
  const items = [], unknown = [], cursors = [];
  let cursor;
  do {
    assert.ok(cursors.length < 90, "unbounded traversal");
    const page = await boardStep(agent, "affected", cursor);
    assert.deepEqual(page.calls, ["affected"]);
    assert.doesNotMatch(JSON.stringify(page), /agent:|claimId|lease|finding|cites|events|sources|hypothesis|Synthetic/);
    assert.ok(page.items.length <= 12 && page.unknown.length <= 9);
    cursors.push(cursor);
    items.push(...page.items);
    unknown.push(...page.unknown);
    if (cursor && page.next) assert.ok(cursor.work < page.next.work ||
      (cursor.work === page.next.work && cursor.offset && (!page.next.offset || page.next.offset > cursor.offset)));
    cursor = page.next;
  } while (cursor);
  assert.equal(new Set(items.map(i => i.delivery)).size, items.length);
  return { items, unknown, cursors };
}

test("affected work reaches completed and active descendants, with grant-local receipts across restarts", async t => {
  const api = await boot(t);
  const { boardStep: step, post, restart, seedActivity } = api;
  const { work, mid, parent, sibling, leaf, finish, separate, original, v2, claim } = await branchFixture(api, false);
  assert.deepEqual((await impacts(api)).items, []);
  const prior = await post("critic", { action: "read", work: parent });
  await seedActivity(v2);
  const { head } = await post("scout", { action: "updates", work });
  await post("critic", write("revisit", head.work, undefined, { revisits: { work, version: 3 },
    plan: { kind: "activity", hypothesis: "Synthetic threshold.", falsifier: "A mean at or below half.", cites: [0] } }));
  const page = await impacts(api);
  assert.deepEqual(page.unknown, []);
  assert.deepEqual(page.items.map(i => i.work).sort(), [mid, parent, leaf, sibling].sort());
  assert.ok(page.cursors.length > 1);
  const replacement = { work: head.work, id: v2.id, archiveSha256: pins.versions[1].sha256 };
  for (const item of page.items) {
    assert.deepEqual(item.origin, { work, version: 3, id: original.source.activity.id, archiveSha256: pins.versions[0].sha256 });
    assert.equal(item.reason, "superseded");
    assert.deepEqual(item.replacement, replacement);
    assert.equal(item.distance, item.work === mid ? 1 : item.work === parent ? 2 : 3);
    assert.equal(item.state, item.work === leaf ? "claimed" : item.work === sibling ? "proposed" : "reviewed");
  }
  const item = page.items.find(i => i.work === leaf);
  const command = { action: "acknowledge", work: leaf, distance: 3, reason: item.reason, delivery: item.delivery };
  for (const altered of [{ work: sibling }, { work: separate }, { delivery: sha("forged") }, { distance: 2 }, { reason: "disputed" }])
    await post("critic", { ...command, ...altered }, 409);
  await post("critic", { ...command, actor: "agent:scout" }, 400);
  const ack = (agent, row, options) => step(agent, "acknowledge", row, options);
  await restart({ fault: true });
  assert.deepEqual(await post("critic", command, 503), { interrupted: true });
  await restart();
  assert.deepEqual(await impacts(api), page);
  assert.equal((await ack("critic", item, { drop: true })).status, "unconfirmed");
  await restart({ offline: true });
  assert.deepEqual(await ack("critic", item), { status: "acknowledged", delivery: item.delivery, duplicate: true,
    calls: ["acknowledge"] });
  const outage = await impacts(api);
  assert.deepEqual(outage.items, []);
  assert.deepEqual(outage.unknown, page.items.map(({ work: target }) => ({ work: target, affected: work, reason: "unavailable" })));
  assert.equal((await ack("scout", item)).status, "unconfirmed");
  await post("scout", await claim(separate));
  await restart({ policy: pins });
  assert.deepEqual((await impacts(api)).items, page.items.filter(i => i.work !== leaf));
  assert.deepEqual((await impacts(api, "scout")).items, page.items);
  const receipts = await Promise.all([ack("scout", item), ack("scout", item)]);
  assert.deepEqual(receipts.map(r => r.duplicate).sort(), [false, true]);
  assert.deepEqual((await impacts(api, "scout")).items, page.items.filter(i => i.work !== leaf));
  assert.equal((await post("scout", finish, 409)).gate.reason, "superseded");
  assert.deepEqual(await post("critic", { action: "read", work: parent }), prior);
  assert.deepEqual(await post("critic", { action: "read", work }), original);
  await restart({ rotate: true });
  await post("former", command, 403);
  assert.deepEqual((await impacts(api, "scout")).items, page.items);
  await restart({ revoke: true });
  for (const agent of ["scout", "copy", "visitor"]) {
    await post(agent, { action: "affected", cursor: page.cursors[1] }, 403);
    await post(agent, command, 403);
  }
  assert.deepEqual((await impacts(api)).items, page.items.filter(i => i.work !== leaf));
  t.diagnostic(JSON.stringify({ pages: page.cursors.length, affected: page.items.length,
    reviewed: page.items.filter(i => i.state === "reviewed").length, offline: outage.unknown.length }));
});

function nextPanel(v2) {
  return { ...v2, id: "fixture-panel-third", supersedes: v2.id, reviewedAt: "2026-10-07T01:00:00.000Z",
    summary: "Synthetic update to the panel scope.", correctionReason: "Synthetic scope clarification." };
}

test("affected work follows pending intermediates across restarts and keeps dissent distinct from supersession", async t => {
  const api = await boot(t);
  const { boardStep: step, post, restart, seedActivity } = api;
  const { work, sibling, leaf, finish, branch, original, v2 } = await branchFixture(api, true);
  const challenge = write("disagree", work, 3, { archiveSha256: original.source.archiveSha256, finishVersion: 3,
    finding: "Synthetic challenge to applying a panel mean to every case.", cites: [0] });
  const cursor = { work: leaf, offset: 2 };
  const { response } = await raceHead(restart, () => step("critic", "affected", cursor), () => post("critic", challenge));
  assert.deepEqual(response.unknown[0], { work: leaf, affected: work, reason: "changed" });
  assert.equal((await post("critic", challenge)).duplicate, true);
  let last = sibling;
  for (let n = 6; n <= 16; n++) last = await branch(last, n);
  let calls = 0;
  await restart({ onHead: async () => { calls++; } });
  const first = await impacts(api);
  assert.equal(first.items.length, 15);
  assert.ok(calls > 0 && calls <= first.cursors.length, "a shared head is observed once per page");
  assert.deepEqual(first.unknown, []);
  const deepest = first.items.find(i => i.work === last);
  assert.equal(deepest.distance, 14);
  assert.deepEqual([deepest.reason, deepest.finishVersion, deepest.count, deepest.origin.version], ["disputed", 3, 1, 4]);
  const boundary = first.cursors.findLast(c => c?.work === last && c.offset > 0);
  assert.ok(boundary.offset >= 8);
  const page = await step("critic", "affected", boundary);
  assert.deepEqual(page.items[0], deepest);
  for (const forged of [{ work: last, offset: -1 }, { work: last, offset: 48 },
    { work: last, offset: 15 }, { work: sha("absent"), offset: 1 }, { ...boundary, origin: work }])
    await post("critic", { action: "affected", cursor: forged }, 400);
  await restart({ offline: true });
  const offline = await step("critic", "affected", boundary);
  assert.deepEqual(offline.items[0], deepest);
  assert.deepEqual(offline.next, page.next);
  assert.deepEqual(offline.unknown[0], { work: last, affected: work, reason: "unavailable" });
  assert.equal((await step("critic", "acknowledge", deepest)).duplicate, false);
  assert.equal((await post("scout", finish, 409)).gate.reason, "disputed");
  await restart();
  assert.ok(!(await step("critic", "affected", boundary)).items.some(i => i.work === last));
  await post("referee", { ...challenge, requestId: randomUUID(), version: 4,
    finding: "Synthetic challenge to the sampling scope." });
  assert.equal((await step("scout", "acknowledge", deepest)).status, "refresh");
  const v3 = nextPanel(v2);
  await seedActivity(v3);
  const updated = await step("critic", "affected", boundary);
  const [dispute, change] = updated.items.filter(i => i.work === last);
  assert.equal(dispute.count, 2);
  assert.equal(dispute.finishVersion, 3);
  assert.notEqual(dispute.delivery, deepest.delivery);
  assert.equal(change.reason, "superseded");
  assert.equal(change.replacement.id, v3.id);
  assert.equal((await step("critic", "acknowledge", deepest)).duplicate, true);
  assert.deepEqual(await step("critic", "affected", boundary), updated);
  const read = await post("critic", { action: "read", work });
  assert.deepEqual(read.outcome, original.outcome);
  assert.deepEqual(read.events.slice(0, 3), original.events);
  assert.equal((await post("critic", { action: "read", work: last })).version, 1);
  t.diagnostic(JSON.stringify({ distance: deepest.distance, pages: first.cursors.length, affected: first.items.length,
    reasons: [dispute.reason, change.reason], originalPreserved: true }));
});

test("affected work acknowledges only the observed head during a concurrent Glim publication", async t => {
  const api = await boot(t);
  const { boardStep: step, restart, seedActivity } = api;
  const { leaf, v2 } = await branchFixture(api, false);
  await seedActivity(v2);
  const old = (await impacts(api)).items.find(i => i.work === leaf);
  const { response } = await raceHead(restart, () => step("critic", "acknowledge", old), () => seedActivity(nextPanel(v2)));
  assert.equal(response.status, "acknowledged");
  assert.equal(response.delivery, old.delivery);
  assert.equal((await step("scout", "acknowledge", old)).status, "refresh");
  const newer = (await impacts(api)).items.find(i => i.work === leaf);
  assert.notEqual(newer.delivery, old.delivery);
  assert.equal(newer.replacement.id, nextPanel(v2).id);
  assert.equal((await step("critic", "acknowledge", old)).duplicate, true);
  await restart({ policy: pins });
  const restricted = await impacts(api);
  assert.deepEqual(restricted.items, []);
  assert.equal(restricted.unknown.length, 4);
  assert.ok(restricted.unknown.every(i => i.reason === "unavailable"));
  assert.ok(!JSON.stringify(restricted).includes(newer.replacement.id));
});

test("affected work reports an unexamined tail at the depth ceiling and advances", async t => {
  const api = await boot(t);
  const { boardStep: step, seedActivity } = api;
  const { work, sibling, branch, v2 } = await branchFixture(api, false);
  let last = sibling;
  for (let i = 0; i < 45; i++) last = await branch(last, 6 + i);
  const beyond = await branch(last, 51);
  await seedActivity(v2);
  const tail = id => step("scout", "affected", { work: id, offset: 42 });
  const covered = await tail(last);
  assert.equal(covered.items[0].distance, 48);
  assert.equal(covered.items[0].origin.work, work);
  assert.deepEqual(covered.unknown, []);
  const cutoff = await tail(beyond);
  assert.deepEqual(cutoff.items, []);
  assert.deepEqual(cutoff.unknown, [{ work: beyond, affected: work, reason: "limit" }]);
  assert.equal((await step("scout","submit",assign(covered.items[0]))).error, "unsafe_path");
  assert.deepEqual((await step("scout","tasks")).items, []);
  if (cutoff.next) assert.deepEqual(cutoff.next, { work: beyond, offset: 0 });
  const decision = await step("scout", "assess", beyond);
  assert.equal(decision.reason, "pending");
});

const recheck = (work, step, version, data = {}) =>
  ({ action: "reconsider", requestId: randomUUID(), work, change: { step, version, ...data } });
const assign = (notice, to = "agent:scout") => recheck(notice.delivery, "assign", undefined, { notice, to });
const conclusion = { finding: "The archived panel mean supplies no revised value for the pinned arithmetic.",
  impact: "unchanged", cites: [0] };
const verifyReading = { verdict: "agree", finding: "The cited panel scope leaves the original arithmetic intact.", cites: [0] };

test("copper sensitivity binds the public export to the frozen pair and preserves the correct finisher", async t => {
  const api = await boot(t);
  const { post, db, restart, seedActivity } = api;
  const { work: prerequisite, mid, v2 } = await branchFixture(api, false);
  const query = { kind: "elastic", element: "Cu", recordId: "fixture-cu" };
  const { work, source: pair } = (await post("scout", { action: "discover", query })).items[0];
  assert.equal(pair.agendaConcept, "agenda/agenda:verification:cu:now");
  await post("scout", write("propose", work, undefined, { query, plan, dependsOn: prerequisite }));
  const inspect = { action: "brief", work, comparison: true };
  const { publicComparison, comparisonSha256, line } = await post("critic", inspect);
  assert.equal(line, 78);
  assert.equal(comparisonSha256, "224e0f73a5e715ceeceb11c085e9ca2c21eed7d4aa08eb3982c70e38a6a447ee");
  assert.equal(sha(JSON.stringify(publicComparison)), comparisonSha256);
  assert.equal(sha((await post("critic", { action: "brief", work })).publicBenchmark),
    "003b3523767cc899b1650594bcb438452371efcd202c67f80e8b51adab328294");
  await post("critic", { ...inspect, work: mid }, 404); // Real implementation, altered prediction.
  await post("critic", { ...inspect, work: prerequisite }, 400);
  const check = write("sensitivity", work, 3, { line, comparisonSha256 });
  await post("critic", { ...check, version: 1 }, 409);
  const claim = write("claim", work, 1);
  await post("scout", claim);
  await post("scout", write("finish", work, 2, { claimId: claim.requestId }));
  const read = { action: "read", work };
  const before = await post("critic", read);
  assert.ok(before.outcome.withinProposedLimit);
  assert.equal((await post("scout", check, 409)).error, "independent_review_required");
  for (const changed of [{ line: 58 }, { line: 178 }, { comparisonSha256: sha("altered") },
      { work: mid }, { version: 2 }]) await post("critic", { ...check, ...changed }, 409);
  await post("critic", { ...check, work: prerequisite }, 400);
  await post("critic", { ...check, publicComparison }, 400);
  await post("critic", { ...check, actor: "agent:scout" }, 400);
  await post("visitor", check, 403);
  await post("copy", check, 403);
  await (await db()).prepare("UPDATE records SET predicted=122.604215 WHERE record_id='fixture-cu'").run();
  const changed = (await post("scout", { action: "discover", query })).items[0];
  assert.notEqual(changed.work, work);
  await post("scout", write("propose", changed.work, undefined, { query, plan }));
  await post("critic", { ...inspect, work: changed.work }, 404);
  await restart({ fault: true, offline: true });
  assert.equal((await post("critic", check, 503)).interrupted, true);
  await restart({ offline: true });
  assert.deepEqual(await post("critic", read), before);
  const responses = await Promise.all([post("critic", check), post("critic", check)]);
  assert.deepEqual(responses.map(r => r.duplicate).sort(), [false, true]);
  await restart({ offline: true, revoke: true });
  assert.equal((await post("critic", check)).duplicate, true);
  await post("scout", inspect, 403);
  await post("scout", check, 403);
  await post("critic", { ...check, line: 77 }, 409);
  await post("referee", { ...check, version: 4, requestId: randomUUID() }, 409);
  const after = await post("referee", read);
  assert.deepEqual(after.events.slice(0, 3), before.events);
  assert.deepEqual(after.outcome, before.outcome);
  assert.deepEqual(after.source, pair);
  assert.deepEqual(after.sensitivity, { actor: "agent:critic", finishVersion: 3, line, comparisonSha256 });
  assert.equal(after.version, 4);
  assert.deepEqual(after.events[3].publicComparison, publicComparison);
  assert.deepEqual(await post("critic", inspect), { publicComparison, comparisonSha256, line });
  await restart();
  await seedActivity(v2);
  const notice = (await impacts(api)).items.find(i => i.work === work);
  await post("critic", assign(notice));
  const task = await post("critic", { action: "task", work: notice.delivery });
  assert.deepEqual(task.original, { actor: "agent:scout", version: 3, outcome: before.outcome });
  t.diagnostic(JSON.stringify({ material: "Cu", line, comparisonSha256, finish: task.original.version,
    checks: after.events.filter(e => e.action === "sensitivity").length, scores: publicComparison.scores }));
});

test("reconsideration separates completed and active targets, hands off and independently checks a pinned finding", async t => {
  const api = await boot(t);
  const { boardStep: step, post, restart, seedActivity } = api;
  const { work: origin, mid, leaf, finish, separate, claim, v2 } = await branchFixture(api, false);
  const read = work => post("critic", { action: "read", work });
  const original = await read(mid), active = await read(leaf);
  await seedActivity(v2);
  const { items } = await impacts(api);
  const reviewed = items.find(i => i.work === mid), pending = items.find(i => i.work === leaf);
  const work = reviewed.delivery;
  const submit = (agent, command, options) => step(agent, "submit", command, options);
  const proposal = assign(reviewed);
  const [a,b] = await Promise.all([submit("critic", proposal), submit("critic", proposal)]);
  assert.deepEqual([a.duplicate, b.duplicate].sort(), [false, true]);
  assert.equal((await submit("referee", assign(reviewed))).error, "task_exists");
  await post("critic", { ...write("message", leaf, 2, { text: "Synthetic" }), requestId: proposal.requestId }, 409);
  await submit("scout", assign(pending));
  for (const item of items.filter(i => ![mid,leaf].includes(i.work))) await submit("critic", assign(item));
  assert.equal((await step("critic","acknowledge",reviewed)).status, "acknowledged");
  const tasks = await step("scout", "tasks");
  assert.deepEqual(tasks.items.map(t => t.work), items.map(i => i.delivery).sort());
  assert.ok(tasks.items.every(t => t.claimable && t.assignee === "agent:scout"));
  assert.equal(tasks.next, null);
  assert.doesNotMatch(JSON.stringify(tasks), /finding|claimId|hypothesis|sources|authority/);
  const claimTask = recheck(work, "claim", 1);
  assert.equal((await submit("referee", claimTask)).error, "unavailable");
  await submit("scout", claimTask);
  const claimed = await step("scout", "task", work);
  assert.equal(claimed.claimId, claimTask.requestId);
  assert.deepEqual(claimed.original, { actor: "agent:scout", version: 3, outcome: original.outcome });
  assert.equal(claimed.evidence.archiveSha256, pins.versions[1].sha256);
  assert.equal(claimed.notice.origin.work, origin);
  const peer = await post("critic", { action:"task", work });
  assert.doesNotMatch(JSON.stringify(peer), /claimId|authority|requestId|reviewerGrant/);
  const transfer = recheck(work, "handoff", 2, { claimId: claimed.claimId, to: "agent:critic", text: "Compare panel scope." });
  await restart({ offline: true });
  assert.equal((await submit("scout", transfer, { drop: true })).status, "unconfirmed");
  const tail = await step("critic", "task", work, { after: 2 });
  assert.deepEqual(tail.events.map(e => [e.actor,e.step,e.to]), [["agent:scout","handoff","agent:critic"]]);
  assert.equal(tail.events[0].text, transfer.change.text);
  const second = recheck(work,"claim",3);
  assert.equal((await submit("critic",second)).gate.reason,"unavailable");
  await restart();
  assert.equal((await submit("scout", transfer)).duplicate,true);
  assert.equal((await submit("critic", second)).version,4);
  const complete = recheck(work, "complete", 4, { ...conclusion, claimId: second.requestId });
  assert.equal((await submit("scout", complete)).error, "claim_required");
  await post("critic", { ...complete, change: { ...complete.change, impact: "no_prior_finding" } }, 400);
  await post("critic", { ...complete, change: { ...complete.change, cites: [11] } }, 400);
  assert.equal((await submit("critic", complete)).version, 5);
  const verify = recheck(work,"verify",5,verifyReading);
  assert.equal((await submit("critic", verify)).error,"independent_review_required");
  assert.equal((await submit("referee", verify, {drop:true})).status,"unconfirmed");
  await restart({offline:true});
  assert.equal((await submit("referee", verify)).duplicate,true);
  assert.equal((await submit("critic", complete)).duplicate,true);
  const final = await step("scout","task",work);
  assert.deepEqual(final.events.map(e => [e.actor,e.step]), [["agent:critic","assign"],["agent:scout","claim"],
    ["agent:scout","handoff"],["agent:critic","claim"],["agent:critic","complete"],["agent:referee","verify"]]);
  assert.equal(final.state,"verified");
  assert.equal(final.result.impact,"unchanged");
  assert.equal(final.verification.verdict,"agree");
  assert.equal((await submit("referee",{...verify,requestId:randomUUID()})).error,"stale_task");
  await restart();
  const open = pending.delivery;
  const next = recheck(open,"claim",1);
  await submit("scout",next);
  assert.equal((await step("scout","task",open)).original,null);
  await post("scout",recheck(open,"complete",2,{ ...conclusion,claimId:next.requestId }),400);
  const noPrior = recheck(open,"complete",2,{ ...conclusion,claimId:next.requestId,impact:"no_prior_finding",
    finding:"The original claim remains open. Check panel coverage before any decision." });
  assert.equal((await submit("scout",noPrior)).version,3);
  assert.equal((await post("scout",finish,409)).gate.reason,"superseded");
  assert.deepEqual(await read(mid),original);
  assert.deepEqual(await read(leaf),active);
  await post("scout",await claim(separate));
  t.diagnostic(JSON.stringify({after:items.length, tasks:tasks.items.length, completed:final.result.impact, active:noPrior.change.impact,
    verified:final.state, events:final.events.length, staleFinish:409, originalPreserved:true, unrelated:"reviewed"}));
});

test("reconsideration rejects invented links, fences late writers and rolls back all three records", async t => {
  const api = await boot(t);
  const { post, restart, seedActivity, boardStep: step } = api;
  const { mid, parent, separate, v2 } = await branchFixture(api, false);
  await seedActivity(v2);
  const { items } = await impacts(api);
  const first = items.find(i => i.work === mid), second = items.find(i => i.work === parent);
  const { delivery: work } = first;
  for (const forged of [{work:separate}, {work:parent}, {distance:2}, {version:4}, {state:"claimed"},
    {origin:{...first.origin,version:1}}, {replacement:{...first.replacement,archiveSha256:sha("unrelated")}},
    {delivery:sha("forged")}]) await post("critic",assign({...first,...forged}),409);
  await post("critic", assign(first,"agent:absent"),400);
  await post("critic", { ...assign(first), actor:"agent:scout" },400);
  await post("critic", { ...assign(first), work:second.delivery },409);
  assert.equal((await step("critic","tasks")).items.length,0);
  await post("critic",assign(first));
  const claim = recheck(work,"claim",1);
  await post("scout",claim);
  const handoff = recheck(work,"handoff",2,{ claimId:claim.requestId,to:"agent:critic",text:"Check the pinned pair." });
  const late = recheck(work,"complete",2,{ ...conclusion, claimId:claim.requestId });
  const race = await raceHead(restart, () => post("scout",late,409), () => post("scout",handoff));
  assert.equal(race.response.error,"stale_task");
  assert.equal((await post("scout",claim)).duplicate,true);
  const taken = recheck(work,"claim",3);
  await post("critic",taken);
  await post("scout",{ ...late,change:{ ...late.change,version:4 } },409);
  const complete = recheck(work,"complete",4,{ ...conclusion,claimId:taken.requestId });
  await restart({fault:true});
  assert.deepEqual(await post("critic",complete,503),{interrupted:true});
  await restart();
  assert.equal((await step("critic","task",work)).events.length,4);
  const replies = await Promise.all([post("critic",complete),post("critic",complete)]);
  assert.deepEqual(replies.map(r=>r.duplicate).sort(),[false,true]);
  await restart({swap:true});
  const dissent = recheck(work,"verify",5,{...verifyReading,verdict:"disagree",
    finding:"The relevance of the panel to this check is still uncertain."});
  // Neither the same alias with another capability nor the same capability
  // under a different alias can independently verify its own conclusion.
  for (const actor of ["critic","scout"]) await post(actor,dissent,409);
  await post("referee",dissent);
  const checked = await step("referee","task",work);
  assert.equal(checked.state,"challenged");
  assert.equal(checked.result.impact,"unchanged");
  assert.equal(checked.verification.verdict,"disagree");
  assert.equal(checked.events.length,6);
  await post("scout",assign(second));
  const id = second.delivery, former = recheck(id,"claim",1);
  await post("scout",former);
  await restart({rotate:true});
  await post("former",former,403);
  await post("scout",former,409);
  assert.equal((await step("scout","task",id)).state,"available");
  const fresh = recheck(id,"claim",2);
  await post("scout",fresh);
  await post("scout",recheck(id,"complete",3,{ ...conclusion,claimId:former.requestId }),409);
  await restart({rotate:true,elapsed:16*60_000});
  await post("scout",recheck(id,"complete",3,{ ...conclusion,claimId:fresh.requestId }),409);
  const replacement = recheck(id,"claim",3);
  await post("referee",replacement);
  await restart({revoke:true,elapsed:16*60_000});
  for (const agent of ["scout","copy","visitor"]) {
    await post(agent,{action:"task",work:id},403);
    await post(agent,{action:"tasks"},403);
    await post(agent,fresh,403);
  }
  assert.equal((await step("referee","task",id)).claimId,replacement.requestId);
  t.diagnostic(JSON.stringify({handoffRace:race.response.error,rollback:true,completions:1,verification:checked.state,
    formerDenied:true,expiredDenied:true}));
});

test("reconsideration cannot verify a superseded result or hide another independent dissent", async t => {
  const api = await boot(t);
  const { post, seedActivity, restart, boardStep: step } = api;
  const { work, mid, parent, original, v2 } = await branchFixture(api,true);
  const oppose = write("disagree",work,3,{archiveSha256:original.source.archiveSha256,
    finishVersion:3,finding:"Do not extrapolate from the panel mean.",cites:[0]});
  await post("critic",oppose);
  const old = (await impacts(api)).items.find(i=>i.work===mid);
  assert.equal(old.reason,"disputed");
  const id = old.delivery;
  await post("critic",assign(old));
  const claim = recheck(id,"claim",1);
  await post("scout",claim);
  const complete = recheck(id,"complete",2,{...conclusion,impact:"inconclusive",claimId:claim.requestId});
  await post("scout",complete);
  const verdict = recheck(id,"verify",3,verifyReading);
  const race = await raceHead(restart, () => post("critic",verdict,503),
    () => post("referee",{...oppose,version:4,requestId:randomUUID(),finding:"The sample limits require review."}));
  assert.equal(race.response.gate.reason,"changed");
  assert.equal((await post("critic",verdict,409)).error, "notice_changed");
  assert.equal((await step("critic","task",id)).state,"completed");
  const next = (await impacts(api)).items.find(i=>i.work===mid);
  assert.notEqual(next.delivery,id);
  assert.equal(next.count,2);
  await post("critic",assign(next));
  const fresh = recheck(next.delivery,"claim",1);
  await post("scout",fresh);
  const result = recheck(next.delivery,"complete",2,{...conclusion,claimId:fresh.requestId});
  const update = await raceHead(restart, () => post("scout",result,409), () => seedActivity(nextPanel(v2)));
  assert.equal(update.calls,2);
  assert.equal(update.response.gate.reason,"superseded");
  assert.equal((await step("critic","task",next.delivery)).state,"claimed");
  const replacement = (await impacts(api)).items.find(i=>i.work===parent && i.reason==="superseded");
  await post("referee",assign(replacement,"agent:critic"));
  const change = recheck(replacement.delivery,"claim",1);
  await post("critic",change);
  await post("critic",recheck(replacement.delivery,"complete",2,{...conclusion,claimId:change.requestId,impact:"changes",
    finding:"Revisit the interpretation separately from the recorded arithmetic."}));
  await restart({offline:true});
  assert.equal((await post("scout",complete)).duplicate,true);
  assert.equal((await step("critic","task",replacement.delivery)).result.impact,"changes");
  assert.deepEqual((await post("critic",{action:"read",work})).outcome,original.outcome);
  t.diagnostic(JSON.stringify({dissentRace:race.response.gate.reason,headRace:update.response.gate.reason,
    causes:(await step("critic","tasks")).items.length,historyPreserved:true}));
});

test("reconsideration pages team tasks and private handoffs separately without bypassing a pending link", async t => {
  const api = await boot(t);
  const { post, seedActivity, restart, boardStep: step } = api;
  const { work, leaf, branch, v2 } = await branchFixture(api,false);
  for (let n = 6; n < 15; n++) await branch(work,n);
  const waiting = await branch(leaf,15);
  await seedActivity(v2);
  const { items } = await impacts(api);
  const blocked = items.find(i => i.work === waiting);
  assert.equal((await post("critic",assign(blocked),409)).gate.reason,"pending");
  for (const item of items) if (item !== blocked) await post("critic",assign(item));
  const first = await step("scout","tasks");
  assert.equal(first.items.length,12);
  const id = first.items[0].work;
  let version = 1;
  for (let n = 0; n < 6; n++) {
    const agent = n%2 ? "critic" : "scout", to = n%2 ? "agent:scout" : "agent:critic";
    const claim = recheck(id,"claim",version++);
    await post(agent,claim);
    await post(agent,recheck(id,"handoff",version++,{claimId:claim.requestId,to,text:"Synthetic transfer."}));
  }
  const start = await step("referee","task",id);
  assert.equal(start.next,12);
  await restart({offline:true});
  const end = await step("scout","task",id,{after:start.next});
  assert.equal(end.next,null);
  assert.deepEqual(end.events.map(e=>[e.version,e.actor,e.step,e.to]),[[13,"agent:critic","handoff","agent:scout"]]);
  const last = await step("critic","tasks",first.next);
  assert.equal(last.next,null);
  assert.deepEqual([...first.items,...last.items].map(i=>i.work), items.filter(i=>i!==blocked).map(i=>i.delivery).sort());
  await post("scout",{action:"task",work:id,after:14},400);
  await post("critic",{action:"tasks",after:"../review:"},400);
});

test("decision gate rechecks a deep archived head changed during finish and keeps unrelated work eligible", async t => {
  const api = await boot(t);
  const { post, seedActivity, boardStep, restart } = api;
  const { work, leaf, finish, sibling, separate, claim, original, v2 } = await branchFixture(api, false);
  const assess = id => boardStep("critic", "assess", id);
  const read = id => post("critic", { action: "read", work: id });
  const before = await read(leaf);
  const page = await boardStep("critic", "follow", { work: leaf });
  assert.equal(page.next.work, work);
  assert.deepEqual(await assess(leaf), { status: "clear", work: leaf, version: 2, visited: 4, calls: ["assess"] });
  await post("copy", { action: "assess", work: leaf }, 403);
  await post("critic", { action: "assess", work: leaf, after: page.next }, 400);
  const { response, calls } = await raceHead(restart, () => post("scout", finish, 409), () => seedActivity(v2));
  const issue = { status: "blocked", reason: "superseded", affected: work };
  assert.equal(calls, 2);
  assert.deepEqual(response.gate, issue);
  assert.deepEqual((await post("critic", write("claim", sibling, 1), 409)).gate, issue);
  assert.deepEqual(await read(leaf), before);
  assert.deepEqual(await read(work), original);
  const tail = await boardStep("critic", "follow", page.next);
  assert.equal(tail.items[0].correction.id, v2.id);
  assert.equal(tail.next, null);
  await restart({ offline: true });
  const unavailable = { status: "unknown", reason: "unavailable", affected: work };
  assert.deepEqual(await assess(leaf), { ...unavailable, work: leaf, version: 2, visited: 4, calls: ["assess"] });
  assert.deepEqual((await post("scout", finish, 503)).gate, unavailable);
  assert.deepEqual((await post("critic", write("claim", sibling, 1), 503)).gate, unavailable);
  assert.deepEqual(await read(leaf), before);
  const handoff = write("handoff", leaf, 2, { claimId: finish.claimId, text: "Wait for a new panel review." });
  await post("scout", handoff);
  const unrelated = await claim(separate);
  await post("scout", unrelated);
  await restart();
  assert.equal((await post("scout", handoff)).duplicate, true);
  assert.equal((await post("scout", unrelated)).duplicate, true);
  assert.deepEqual((await post("critic", write("claim", leaf, 3), 409)).gate, issue);
  assert.deepEqual(await read(work), original);
  t.diagnostic(JSON.stringify({ depth: 4, calls, reason: issue.reason, offline: unavailable.status, unrelated: "reviewed" }));
});

test("decision gate fences a concurrent independent dispute beyond the first page in the write transaction", async t => {
  const api = await boot(t);
  const { post, restart, boardStep } = api;
  const { work, leaf, finish, sibling, separate, original } = await branchFixture(api, true);
  const challenge = write("disagree", work, 3, { finishVersion: 3, archiveSha256: original.source.archiveSha256,
    finding: "A mean alone does not establish the threshold for every case.", cites: [0] });
  await post("scout", challenge, 409);
  const { response } = await raceHead(restart, () => post("scout", finish, 409), () => post("critic", challenge));
  const issue = { status: "blocked", reason: "disputed", affected: work };
  assert.deepEqual(response.gate, issue);
  await restart({ offline: true });
  assert.deepEqual(await boardStep("critic", "assess", sibling),
    { work: sibling, visited: 4, version: 1, ...issue, calls: ["assess"] });
  assert.equal((await post("critic", challenge)).duplicate, true);
  const priorClaim = { action: "claim", requestId: finish.claimId, work: leaf, version: 1 };
  assert.deepEqual(await post("scout", priorClaim), { work: leaf, version: 2, duplicate: true });
  await post("scout", { ...priorClaim, version: 2 }, 409);
  const prior = await post("critic", { action: "read", work });
  assert.deepEqual(prior.events.slice(0,3), original.events);
  assert.deepEqual(prior.outcome, original.outcome);
  assert.equal(prior.events[3].actor, "agent:critic");
  assert.equal((await post("critic", { action: "read", work: leaf })).version, 2);
  assert.deepEqual((await post("scout", finish, 409)).gate, issue);
  assert.deepEqual((await post("critic", write("claim", sibling, 1), 409)).gate, issue);
  const { items } = await post("critic", { action: "list" });
  assert.equal(items.find(row => row.work === sibling).claimable, false);
  assert.equal(items.find(row => row.work === separate).claimable, true);
  await restart({ revoke: true });
  await post("scout", finish, 403);
  await post("scout", priorClaim, 403);
  assert.deepEqual((await post("critic", write("claim", leaf, 2), 409)).gate, issue);
  t.diagnostic(JSON.stringify({ depth: 4, reason: issue.reason, finishVersion: prior.dispute.finishVersion,
    outcomePreserved: true, leafVersion: 2 }));
});

test("decision gate reports a depth limit even if a caller follows every cursor", async t => {
  const { db, boardStep, post } = await boot(t);
  const chain = [];
  for (let n = 0; n < 13; n++) {
    await (await db()).prepare("UPDATE records SET predicted=? WHERE record_id='fixture-1'").bind(110+n).run();
    const { work } = (await post("scout", { action: "discover", query: source })).items[0];
    await post("scout", write("propose", work, undefined, { plan, query: source, dependsOn: chain.at(-1) }));
    chain.push(work);
    if (n === 12) break;
    const claim = write("claim", work, 1);
    await post("scout", claim);
    await post("scout", write("finish", work, 2, { claimId: claim.requestId }));
  }
  const work = chain.at(-1);
  let cursor = { work };
  const seen = [];
  for (let n = 0; n < 5; n++) {
    const page = await boardStep(n % 2 ? "critic" : "scout", "follow", cursor);
    assert.equal(page.status, "page");
    assert.ok(page.items.length <= 3 && page.calls.length <= 4);
    seen.push(...page.items.map(r => r.work));
    cursor = page.next;
  }
  assert.equal(cursor, null);
  assert.deepEqual(seen, chain.toReversed());
  const issue = { status: "unknown", reason: "limit", affected: chain[0] };
  assert.deepEqual(await boardStep("critic", "assess", work),
    { work, visited: 12, version: 1, ...issue, calls: ["assess"] });
  const claim = write("claim", work, 1);
  await post("critic", { ...claim, checked: seen }, 400);
  assert.deepEqual((await post("critic", claim, 503)).gate, issue);
  const last = await post("critic", { action: "read", work });
  assert.ok(last.waiting && !last.claimable && !last.lease && last.version === 1);
});

test("private pilot cannot write with a valid grant but absent runtime selector", async t => {
  const { post, invoke, seedActivity } = await boot(t, true, true);
  for (const row of await panelRecords()) await seedActivity(row);
  const [agent, instance] = phases[0];
  assert.equal((await invoke(agent, instance)).status, "errored");
  assert.deepEqual(await post("audit", { action: "list" }), { items: [], next: null });
});

test("retired private pilot stops before claiming an already superseded opening", async t => {
  const { invoke, seedActivity, post } = await boot(t, true);
  for (const row of await panelRecords()) await seedActivity(row);
  assert.equal((await invoke("scout", phases[0][1])).status, "errored");
  const { items } = await post("audit", { action: "list" });
  assert.equal(items.length, 1);
  assert.equal(items[0].state, "proposed");
  assert.equal(items[0].version, 1);
  assert.equal((await post("audit", write("claim", items[0].work, 1), 409)).gate.reason, "superseded");
});

test("private pilot resumes a pre-correction handoff in separate Workflow instances across restarts", async t => {
  const { invoke, seedActivity, restart, db, post } = await boot(t, true);
  const records = await panelRecords();
  await seedActivity(records[0]);
  assert.equal((await invoke("critic", phases[0][1])).status, "errored");
  assert.equal((await invoke("scout", "panel-v1-fence", { action: "list" })).status, "errored");
  assert.equal((await invoke("scout", "other", { action: "list" })).status, "errored");
  // Use the actual Scout service binding while v1 is still current. Never
  // exempt the retired opening from the decision gate or modify its bundle.
  const query = { kind: "activity", id: records[0].id };
  const { work } = (await post("audit", { action: "discover", query })).items[0];
  await post("audit", write("propose", work, undefined, { query, plan: { kind: "activity",
    hypothesis: "All individual cases may have passed.", falsifier: "Find a case at or below half.", cites: [0] } }));
  const first = write("claim", work, 1);
  await post("audit", first);
  await post("audit", write("handoff", work, 2, { claimId: first.requestId, text: "Check the denominator.", cites: [0] }));
  await seedActivity(records[1]);
  let count = 0;
  for (const [role, instance, calls] of phases.slice(1)) {
    if (instance === "panel-v1-compare") {
      await restart({ disabled: true, offline: true });
      await (await db()).prepare("SELECT 1").first();
    }
    await restart({ policy: pins, disabled: instance === "panel-v1-closed", freshPilot: instance === "panel-v1-compare" });
    const result = await invoke(role, instance);
    assert.equal(result.status, "complete", instance + " " + result.error?.message);
    assert.deepEqual(result.output, { role, instance, calls, passed: true });
    count += calls;
  }
  assert.equal(count, 22);
  assert.deepEqual((await (await db()).prepare("SELECT payload FROM public_research_activity ORDER BY id").all())
    .results.map(r => JSON.parse(r.payload)), records);
});

test("an archived panel correction produces independent work and a resumable evidence graph", async t => {
  const { post, inbox, compare, seedActivity, restart, db } = await boot(t);
  const [first, corrected] = await panelRecords();
  await seedActivity(first);
  const query = { kind: "activity", id: first.id };
  const { work } = (await post("scout", { action: "discover", query })).items[0];
  const initial = { kind: "activity", hypothesis: "The summary might imply every configuration passed.",
    falsifier: "Find any configuration at or below one half.", cites: [0] };
  await post("scout", write("propose", work, undefined, { query, plan: initial }));
  const claim = write("claim", work, 1);
  await post("scout", claim);
  const dependent = (await post("scout", { action: "discover", query: source })).items[0].work;
  await post("scout", write("propose", dependent, undefined, { query: source, plan, dependsOn: work }));
  const related = match => ({ action: "related", match });
  const lookup = match => post("critic", related(match));
  assert.equal((await lookup({ work })).items[0].waiting, true);
  const other = { kind: "activity", hypothesis: "Both panel means exceed one half, but some individual cases do not.",
    falsifier: "Reject if either mean is at most one half or both panels have all cases above it.", cites: [0] };
  const revisit = (target, version) => write("revisit", target, undefined, { revisits: { work, version }, plan: other });
  await post("critic", revisit("f".repeat(64), 2), 409);
  await seedActivity(corrected);
  await restart();
  const notice = (await inbox("critic")).notices.find(n => n.work === work);
  assert.equal(notice.reason, "superseded");
  assert.equal(notice.id, corrected.id);
  const head = notice.replacement;
  const old = revisit(head, notice.version);
  await post("scout", write("progress", work, 2, { claimId: claim.requestId, text: "Private denominator check." }));
  assert.equal((await post("critic", old, 409)).error, "stale_review");
  const before = await post("critic", { action: "read", work });
  const fresh = (await inbox("critic")).notices.find(n => n.work === work);
  const delta = await compare("critic", fresh);
  assert.equal(delta.status, "compared");
  assert.equal(delta.next, "propose");
  assert.equal(delta.reason, corrected.correctionReason);
  assert.equal(delta.supersedes, first.id);
  assert.equal(delta.activityId, first.activityId);
  assert.equal(delta.evidenceKind, "archived_analysis");
  assert.equal(delta.to.verification, "arithmetic_checked");
  assert.deepEqual(delta.changes.map(change => change.field), ["summary","findings"]);
  assert.deepEqual(delta.sources, corrected.sources);
  assert.equal(delta.to.work, head);
  assert.equal(delta.revisits.version, before.version);
  assert.deepEqual(await compare("critic", { ...fresh, id:"unrelated" }, 503), { calls:["updates","brief"] });
  const proposal = write("revisit", delta.to.work, undefined, { revisits:delta.revisits, plan:other });
  await post("copy", proposal, 403);
  await post("visitor", related({ work }), 403);
  await post("critic", related({ work, evidence: first.id }), 400);
  await post("critic", { ...proposal, revisits: { work: dependent, version: 1 } }, 400);
  await post("critic", { ...proposal, dependsOn: work }, 400);
  await post("critic", { ...proposal, plan: { ...other, cites: [1] } }, 400);
  await post("critic", { ...proposal, work: "e".repeat(64) }, 409);
  assert.equal((await lookup({ activityId: first.activityId })).items.length, 1);
  const lost = () => post("critic", proposal, 503, { "X-Fixture-Lost":"1" });
  assert.deepEqual(await Promise.all([lost(), lost()]), [{ lost: true }, { lost: true }]);
  await restart({ offline: true });
  assert.deepEqual(await post("critic", proposal), { work: head, version: 1, duplicate: true });
  await post("critic", { ...proposal, plan: initial }, 409);
  await post("scout", revisit(head, before.version), 503);
  const graph = await lookup({ work });
  assert.deepEqual(graph.items.map(row => row.work).sort(), [head, dependent].sort());
  assert.equal(graph.items.find(row => row.dependsOn === work).waiting, true);
  const follow = graph.items.find(row => row.revisits);
  assert.deepEqual(follow, { work: head, version: 1, evidence: corrected.id, activityId: corrected.activityId,
    kind: "activity", revisits: { work, version: 3 }, state: "proposed", waiting: false, claimable: true });
  assert.doesNotMatch(JSON.stringify(graph), /Private|hypothesis|claimId|critic|scout|findings/);
  assert.deepEqual((await lookup({ evidence: corrected.id })).items, [follow]);
  assert.equal((await lookup({ activityId: first.activityId })).items.length, 2);
  assert.equal((await lookup({ concept: "agenda/agenda:verification:ni:now" })).items[0].work, dependent);
  assert.equal((await lookup({ concept: "records/fixture-1" })).items[0].evidence, "record:fixture-1");
  await restart();
  await post("scout", revisit(head, before.version), 409);
  const resume = await post("scout", { action: "read", work: follow.work });
  assert.equal(resume.events.length, 1);
  assert.equal(resume.events[0].actor, "agent:critic");
  assert.equal(resume.outcome, undefined);
  assert.equal(resume.lease, undefined);
  assert.deepEqual(resume.source.activity, corrected);
  assert.equal(resume.source.archiveSha256, sha(JSON.stringify(corrected)));
  assert.deepEqual(await post("critic", { action: "brief", work: head }), { publicActivity: corrected });
  assert.deepEqual(resume.plan, other);
  const second = write("claim", follow.work, resume.version);
  await post("scout", second);
  await restart();
  const mine = related({ mine: true });
  await post("critic", related({ mine: "scout" }), 400);
  assert.deepEqual((await post("critic", mine)).items, []);
  assert.deepEqual((await post("scout", mine)).items.map(item => item.work).sort(), [work, head].sort());
  const notices = (await inbox("scout")).notices;
  assert.deepEqual(notices.find(n => n.work === head),
    { work: head, version: 2, evidence: corrected.id, reason: "resume" });
  assert.equal(notices.find(n => n.work === work).reason, "superseded");
  const recovered = await post("scout", { action:"read", work:head, after:follow.version });
  assert.equal(recovered.lease.owner, "agent:scout");
  assert.equal(recovered.lease.claimId, second.requestId);
  const counts = [...resume.source.activity.findings[2].matchAll(/(\d+) of (\d+) (MatPES|OMat24)/g)];
  assert.deepEqual(counts.map(([, , n, panel]) => [panel, Number(n)]), [["MatPES",400], ["OMat24",400]]);
  assert.match(resume.source.activity.summary, /71\.00 percent .*MatPES and 76\.52 percent on OMat24/);
  const below = counts.map(([, n, total]) => Number(total) - Number(n));
  assert.deepEqual(below, [94, 71]);
  const review = { finding: "Both panel means passed. At or below half on MatPES and OMat24 respectively: " +
    below.join(" and ") + " cases. Archived descriptive result only.", cites: [0] };
  const finish = write("finish", head, recovered.version, { claimId: recovered.lease.claimId, review });
  await post("critic", finish, 409);
  await post("scout", finish);
  await restart({ revoke: true });
  await post("scout", related({ work }), 403);
  await post("scout", finish, 403);
  const tail = await post("critic", { action: "read", work: head, after: follow.version });
  assert.deepEqual(tail.events.map(e => e.action), ["claim","finish"]);
  assert.deepEqual(tail.outcome, { kind: "agent_review", ...review });
  assert.equal((await lookup({ work })).items.find(row => row.work === dependent).waiting, true);
  const original = await post("critic", { action: "read", work });
  assert.deepEqual(original.events, before.events);
  assert.equal(original.outcome, undefined);
  assert.equal(original.revoked, true);
  assert.deepEqual((await (await db()).prepare("SELECT payload FROM public_research_activity ORDER BY id").all())
    .results.map(row => JSON.parse(row.payload)), [first, corrected]);
  t.diagnostic(JSON.stringify({ prior: first.id, priorVersion: follow.revisits.version, head: corrected.id,
    proposal: follow.work, actions: [...resume.events, ...tail.events].map(e => [e.actor,e.action]), below }));
});

function correctionPair() {
  const first = libraryFixture();
  return [first, { ...first, id: "fixture-162-recount", supersedes: first.id,
    summary: "The arithmetic projects an evaluation count. Time was not measured.",
    reviewedAt: "2026-01-03T00:00:00.000Z", correctionReason: "Synthetic scope clarification.",
    sources: first.sources.slice(0, 2) }];
}

test("correction board resumes a paged handoff and keeps cited disagreement discoverable", async t => {
  const { boardStep: step, post, restart, seedActivity } = await boot(t);
  const [first, second] = correctionPair();
  await seedActivity(first);
  const query = { kind: "activity", id: first.id };
  const { work: prior } = (await post("scout", { action: "discover", query })).items[0];
  const initial = { kind: "activity", hypothesis: "Synthetic original hypothesis.",
    falsifier: "A different denominator would change the interpretation.", cites: [1] };
  await post("scout", write("propose", prior, undefined, { query, plan: initial }));
  const old = await post("scout", { action: "read", work: prior });
  assert.deepEqual((await step("critic", "scan")).items, []);
  await seedActivity(second);
  const start = await step("scout", "scan");
  assert.equal(start.next, null);
  assert.equal(start.items[0].next, "propose");
  assert.equal(start.items[0].notice.affected, prior);
  assert.deepEqual(start.calls, ["list", "updates"]);
  const delta = await step("critic", "compare", start.items[0].notice);
  assert.equal(delta.status, "compared");
  assert.equal(delta.sources.length, 2);
  const { work, archiveSha256 } = delta.to;
  const pin = { work, archiveSha256 };
  const proposal = { ...pin, action: "revisit", requestId: randomUUID(), revisits: delta.revisits,
    plan: { kind: "activity", hypothesis: "Projected evaluation counts could imply less elapsed time.",
      falsifier: "If evaluations have unequal costs, comparing counts alone is insufficient.", cites: [0, 1] } };
  const submit = (agent, command, options) => step(agent, "submit", command, options);
  assert.deepEqual(await submit("scout", { ...proposal, archiveSha256: undefined }, { status: 503 }), { calls: [] });
  assert.deepEqual(await submit("scout", { ...proposal, action: "propose" }, { status: 503 }), { calls: [] });
  assert.equal((await submit("critic", { ...proposal, archiveSha256: delta.from.archiveSha256 })).status, "conflict");
  assert.equal((await submit("critic", proposal, { drop: true })).status, "unconfirmed");
  await restart({ offline: true });
  const again = await submit("critic", proposal);
  assert.deepEqual(again, { status: "saved", work, version: 1, duplicate: true, calls: ["revisit"] });
  assert.equal((await step("referee", "resume", work)).freshness, "unavailable");
  assert.ok((await step("scout", "scan")).items.every(i => i.next === "unavailable"));
  await restart();
  const claims = ["scout", "critic"].map(agent => ({ agent, cmd: write("claim", work, 1, pin) }));
  const race = await Promise.all(claims.map(({ agent, cmd }) => submit(agent, cmd)));
  assert.deepEqual(race.map(r => r.status).sort(), ["conflict", "saved"]);
  const winner = race.findIndex(r => r.status === "saved");
  const { agent: owner, cmd: { requestId: claimId } } = claims[winner];
  const { agent: other } = claims[1 - winner];
  assert.equal((await step(owner, "scan")).items[0].next, "resume");
  assert.equal((await step(other, "scan")).items[0].next, "busy");
  const observed = await step(other, "resume", work);
  assert.equal(observed.lease, undefined);
  assert.ok(!JSON.stringify(observed).includes(claimId));
  for (let version = 2; version < 12; version++) {
    const progress = write("progress", work, version, { ...pin, claimId, text: "Private check " + version });
    assert.equal((await submit(owner, progress)).version, version + 1);
  }
  const transfer = write("handoff", work, 12, { ...pin, claimId, text: "Check time assumptions.", cites: [1] });
  assert.equal((await submit(owner, transfer)).version, 13);
  await restart();
  const queue = await step(other, "scan");
  assert.equal(queue.items[0].next, "claim");
  assert.doesNotMatch(JSON.stringify(queue), /Private|claimId|agent:|hypothesis|sources|time assumptions/);
  const page = await step(other, "resume", work);
  assert.equal(page.next, 12);
  assert.deepEqual(page.source.activity, second);
  assert.deepEqual(page.revisits, { work: prior, version: 1 });
  const tail = await step(other, "resume", work, { after: page.next });
  assert.equal(tail.next, null);
  assert.equal(tail.events[0].text, transfer.text);
  assert.equal(tail.events[0].actor, "agent:" + owner);
  const takeover = write("claim", work, tail.version, pin);
  assert.equal((await submit(other, takeover)).version, 14);
  await restart();
  assert.deepEqual((await step(owner, "mine")).items, []);
  assert.deepEqual(await step(other, "mine"), {
    items: [{ work, version: 14, revisits: delta.revisits }], next: null, calls: ["related"],
  });
  const resumed = await step(other, "resume", work, { after: tail.version });
  assert.equal(resumed.lease.claimId, takeover.requestId);
  assert.equal(resumed.freshness, "current");
  const finish = write("finish", work, resumed.version, { ...pin, claimId: resumed.lease.claimId,
    review: { finding: "Counts might proxy elapsed time under a uniform cost assumption.", cites: [1] } });
  assert.equal((await submit(owner, { ...finish, claimId })).status, "conflict");
  assert.equal((await submit(owner, finish)).status, "conflict");
  assert.equal((await submit(other, finish)).version, 15);
  assert.deepEqual((await step("referee", "scan")).items, []);
  const result = await step("referee", "resume", work, { after: 14 });
  const dissent = write("disagree", work, result.version, { ...pin, finishVersion: result.finishVersion,
    finding: "The source gives no measurement of cost per evaluation.", cites: [0, 1] });
  assert.equal((await submit(other, dissent)).status, "conflict");
  assert.equal((await submit("referee", dissent)).version, 16);
  await restart({ revoke: true });
  assert.deepEqual(await step("scout", "scan", undefined, { status: 503 }), { calls: ["list"] });
  assert.deepEqual(await step("copy", "resume", work, { status: 503 }), { calls: ["read"] });
  const follow = await step("critic", "scan");
  assert.equal(follow.items[0].next, "disputed");
  assert.doesNotMatch(JSON.stringify(follow), /measurement|Private|agent:|claimId|finding/);
  const history = await step("critic", "resume", work, { after: result.version });
  assert.equal(history.events[0].finding, dissent.finding);
  assert.equal(history.events[0].actor, "agent:referee");
  assert.equal(history.outcome.finding, finish.review.finding);
  assert.equal(history.finishVersion, 15);
  assert.deepEqual(await post("critic", { action: "read", work: prior }), old);
  await seedActivity({ ...second, id: "fixture-third", supersedes: second.id,
    reviewedAt: "2026-01-04T00:00:00.000Z", summary: "Another synthetic change." });
  assert.equal((await step("critic", "resume", work)).freshness, "superseded");
  const superseded = await step("critic", "scan");
  assert.ok(superseded.calls.length <= 4);
  assert.ok(superseded.items.some(i => i.next === "disputed" && i.work === work));
  assert.ok(superseded.items.some(i => i.next === "propose" && i.notice.affected === work));
  assert.equal((await submit("referee", dissent)).duplicate, true);
  assert.equal((await submit("critic", { ...dissent, requestId: randomUUID(), version: 16 })).status, "conflict");
  assert.equal((await step("critic", "compare", start.items[0].notice)).status, "refresh");
  t.diagnostic(JSON.stringify({ page: page.next, handoff: tail.version, finish: history.finishVersion,
    disagreement: history.version, next: follow.items[0].next, priorPreserved: true }));
});

test("independent disagreement targets a frozen finish and fences direct dependents after restart", async t => {
  const { post, restart, seedActivity, trail } = await boot(t);
  const [first, latest] = correctionPair();
  for (const row of [first, latest]) await seedActivity(row);
  const query = { kind: "activity", id: first.id };
  const { work: prior } = (await post("scout", { action: "discover", query })).items[0];
  const question = { kind: "activity", hypothesis: "A count ratio may predict time.",
    falsifier: "Unequal evaluation durations would break that conversion.", cites: [0] };
  await post("scout", write("propose", prior, undefined, { query, plan: question }));
  const { head: { work, source: { archiveSha256 } } } = await post("critic", { action: "updates", work: prior });
  await post("critic", write("revisit", work, undefined, { revisits: { work: prior, version: 1 }, plan: question }));
  const claim = write("claim", work, 1);
  await post("scout", claim);
  const finish = write("finish", work, 2, { claimId: claim.requestId,
    review: { finding: "A constant cost per evaluation might be plausible.", cites: [1] } });
  await post("scout", finish);
  const read = () => post("critic", { action: "read", work });
  const before = await read();
  const { work: dependent } = (await post("critic", { action: "discover", query: source })).items[0];
  await post("critic", write("propose", dependent, undefined, { dependsOn: work, plan, query: source }));
  const dependentClaim = write("claim", dependent, 1);
  await post("critic", dependentClaim);

  const challenge = write("disagree", work, 3, { archiveSha256, finishVersion: 3, cites: [0, 1],
    finding: "Evaluation counts do not bound time per evaluation. Timing remains unresolved." });
  for (const agent of ["copy", "visitor", "unknown"]) await post(agent, challenge, 403);
  await post("scout", challenge, 409);
  await post("critic", { ...challenge, finishVersion: 2 }, 409);
  await post("critic", { ...challenge, archiveSha256: "0".repeat(64) }, 409);
  await post("critic", { ...challenge, cites: [2] }, 400);
  await post("critic", { ...challenge, actor: "agent:referee" }, 400);
  await post("critic", { ...challenge, finding: "https://fixture.invalid/private" }, 400);
  await restart({ fault: true });
  assert.deepEqual(await post("critic", challenge, 503), { interrupted: true });
  await restart();
  assert.deepEqual(await read(), before);
  const lost = () => post("critic", challenge, 503, { "X-Fixture-Lost": "1" });
  assert.deepEqual(await Promise.all([lost(), lost()]), [{ lost: true }, { lost: true }]);
  await restart({ offline: true });
  assert.deepEqual(await post("critic", challenge), { work, version: 4, duplicate: true });
  assert.deepEqual(await post("scout", finish), { work, version: 3, duplicate: true });
  await post("critic", { ...challenge, finding: "Replace prior response." }, 409);
  const disputed = await read();
  assert.deepEqual(disputed.outcome, before.outcome);
  assert.deepEqual(disputed.events.slice(0, 3), before.events);
  assert.deepEqual(disputed.dispute, { finishVersion: 3, count: 1 });
  assert.equal(disputed.events[3].actor, "agent:critic");
  assert.equal(disputed.events[3].outcome, undefined);
  assert.equal(disputed.events[3].finding, challenge.finding);
  await post("critic", write("finish", dependent, 2, { claimId: dependentClaim.requestId }), 409);
  await post("critic", write("block", dependent, 2, { claimId: dependentClaim.requestId, text: "Check timing." }));
  await post("scout", write("claim", dependent, 3), 409);
  await restart({ rotate: true });
  const second = { ...challenge, version: 4, requestId: randomUUID() };
  await post("scout", second, 409);
  await post("critic", second, 409);
  await post("referee", challenge, 409);
  await post("referee", { ...second, finishVersion: 4 }, 409);
  await post("referee", { ...second, finding: "There are no per-case timings.", cites: [0] });
  const links = await trail("scout", { work: dependent });
  assert.deepEqual(links.items[1].dispute, { finishVersion: 3, count: 2 });
  assert.doesNotMatch(JSON.stringify(links), /timing|agent:|finding|cites/);
  const change = await post("scout", { action: "updates", work: prior });
  assert.deepEqual(change.review.dispute, links.items[1].dispute);
  assert.equal((await read()).events.length, 5);
  assert.equal((await post("scout", { action: "read", work: prior })).version, 1);
});

test("a pinned evidence grant cannot enumerate, widen scope or mistake an unapproved correction for current", async t => {
  const { post, restart, seedActivity, inbox, boardStep } = await boot(t);
  const [original, corrected] = await panelRecords();
  await seedActivity(original);
  await seedActivity(corrected);
  const outside = libraryFixture();
  await seedActivity(outside);
  const versions = [original, corrected].map(row => ({ id: row.id, sha256: sha(JSON.stringify(row)) }));
  const policy = { kind:"pinned", activityId:original.activityId, versions };
  const query = { kind:"activity", id:original.id };
  await restart({ policy:null });
  await post("ledger-authorized", query, 403);
  await restart({ policy });
  await post("ledger-copy", query, 403);
  for (const denied of [{ kind:"activity" }, { kind:"activity", id:outside.id }, source,
    { kind:"head", id:original.id, archiveSha256:"0".repeat(64) }]) {
    assert.equal(await post("ledger-authorized", denied, 403), null);
  }
  assert.equal(await post("ledger-authorized", { ...query, policy:{ kind:"indexed" } }, 400), null);
  const { work } = (await post("scout", { action:"discover", query })).items[0];
  const plan = { kind:"activity", hypothesis:"Check whether the threshold applies to the panels.",
    falsifier:"Reject if either mean is at or below one half.", cites:[0] };
  await post("scout", write("propose", work, undefined, { query, plan }));
  const prior = { work, version:1 };
  const change = await post("critic", { action:"updates", work });
  assert.deepEqual(change.head.source.activity, corrected);
  const follow = write("revisit", change.head.work, undefined, { revisits:prior, plan });
  await post("critic", follow);
  const claim = write("claim", follow.work, 1);
  await post("scout", claim);
  await seedActivity({ ...corrected, id:"fixture-later", supersedes:corrected.id,
    reviewedAt:"2026-10-07T02:00:00.000Z", correctionReason:"Synthetic scope test only.",
    summary:"Synthetic unapproved version. Never return this body." });
  await restart({ policy });
  await post("ledger-authorized", { kind:"activity", id:"fixture-later" }, 403);
  assert.equal(await post("ledger-authorized", { kind:"head", id:original.id, archiveSha256:versions[0].sha256 }, 503), null);
  await post("critic", { action:"updates", work }, 503);
  assert.deepEqual((await boardStep("scout", "mine")).items, [{ work: follow.work, version: 2, revisits: prior }]);
  assert.deepEqual((await boardStep("critic", "mine")).items, []);
  const finish = write("finish", follow.work, 2, { claimId: claim.requestId, review: { finding: "Superseded.", cites: [0] } });
  await post("scout", finish, 503);
  const pinnedFinish = { ...finish, archiveSha256: versions[1].sha256 };
  assert.deepEqual(await boardStep("scout", "submit", pinnedFinish), { status: "conflict", calls: ["finish"],
    gate: { status: "unknown", reason: "unavailable", affected: follow.work } });
  const batch = await inbox("scout");
  assert.equal(batch.notices.length, 2);
  assert.ok(batch.notices.every(row => row.reason === "unavailable"));
  assert.deepEqual(await post("critic", follow), { work:follow.work, version:1, duplicate:true });
  assert.deepEqual((await post("critic", { action:"read", work })).source.activity, original);
  await restart();
  assert.equal((await post("scout", finish, 409)).error, "source_changed");
  assert.deepEqual(await boardStep("scout", "submit", pinnedFinish), { status: "conflict", calls: ["finish"],
    gate: { status: "blocked", reason: "superseded", affected: follow.work } });
  const [stale] = (await boardStep("scout", "mine")).items;
  assert.equal((await boardStep("scout", "resume", stale.work)).freshness, "superseded");
  await post("scout", write("handoff", follow.work, 2, { claimId: claim.requestId, text: "A newer correction exists." }));
  assert.equal((await post("critic", write("claim", follow.work, 3), 409)).error, "source_changed");
});

test("static grants only, no browser or token fallback, bounded private input", async t => {
  const { post, restart, operatorRpc } = await boot(t);
  const list = { action: "list" };
  for (const name of ["unknown", "visitor", "pilot"]) await post(name, list, 403);
  for (const header of ["X-Fixture-Origin", "Cookie", "Authorization", "X-Internal-Token", "Cf-Access-Jwt-Assertion"])
    await post("scout", list, 403, { [header]: "fixture" });
  await post("scout", list, 403, { "Content-Type": "text/plain" });
  await post("scout", { ...list, agent: "critic" }, 400);
  await post("scout", { ...list, extra: "A".repeat(8192) }, 413);
  const discover = { action: "discover", query: source };
  const { work } = (await post("scout", discover)).items[0];
  const proposal = write("propose", work, undefined, { query: source, plan });
  assert.equal((await operatorRpc(proposal)).status, 403);
  await post("scout", { ...proposal, actor: "human" }, 400);
  await post("scout", { ...proposal, source: { predicted: 1 } }, 400);
  await post("scout", { ...proposal, dependsOn: "a".repeat(64) }, 409);
  await post("scout", write("message", work, 1, { text: "https://fixture.invalid/" }), 400);
  assert.deepEqual((await post("scout", list)).items, []);
  await restart({ scope: "wrong" });
  await post("scout", discover, 503);
  await restart({ disabled: true });
  await post("scout", list, 403);
  await post("scout", { action: "related", match: { work } }, 403);
  await post("scout", { action: "revisit", work }, 403);
});

test("discovery requires indexed links, the board pages frozen versions even after their upstream changes", async t => {
  const { post, db, inbox, boardStep } = await boot(t);
  const ledger = await db();
  const discover = { action: "discover", query: source };
  const ids = [];
  for (let value = 110; value < 123; value++) {
    await ledger.prepare("UPDATE records SET predicted=? WHERE record_id='fixture-1'").bind(value).run();
    const { work, review } = (await post("scout", discover)).items[0];
    assert.equal(review, null);
    await post("scout", write("propose", work, undefined, { plan, query: source }));
    ids.push(work);
  }
  await ledger.prepare("DELETE FROM knowledge_documents WHERE source_kind='agenda_task'").run();
  assert.deepEqual((await post("critic", discover)).items, []);
  const first = await post("critic", { action: "list" });
  assert.equal(first.items.length, 12);
  const last = await post("critic", { action: "list", after: first.next });
  assert.equal(last.next, null);
  assert.deepEqual([...first.items, ...last.items].map(item => item.work), ids.sort());
  const empty = await post("critic", { action:"related", match:{ work: ids[0] } });
  assert.deepEqual(empty, { items: [], next: first.next });
  const edges = { action:"related", match:{ evidence:"record:fixture-1" } };
  const a = await post("critic", edges);
  const b = await post("critic", { ...edges, after:a.next });
  assert.deepEqual([...a.items,...b.items].map(row => row.work), ids);
  assert.equal(b.next, null);
  const scanned = [];
  let after;
  for (let n = 0; n < 5; n++) {
    const batch = await inbox("critic", after);
    assert.deepEqual(await boardStep("critic", "scan", after), { items: [], next: batch.next, calls: ["list"] });
    assert.deepEqual(batch.calls, ["list"]);
    assert.ok(batch.notices.length <= 3);
    scanned.push(...batch.notices.map(i => i.work));
    after = batch.next;
  }
  assert.equal(after, null);
  assert.deepEqual(scanned, ids);
});

test("a changed source requires rediscovery, concurrent retries commit once, expired claims cannot write offline", async t => {
  const { post, db, restart, inbox } = await boot(t);
  const discover = { action: "discover", query: source };
  const original = (await post("scout", discover)).items[0];
  await (await db()).prepare("UPDATE records SET predicted=125 WHERE record_id='fixture-1'").run();
  const stale = write("propose", original.work, undefined, { query: source, plan });
  assert.equal((await post("scout", stale, 409)).error, "source_changed");
  const { work } = (await post("scout", discover)).items[0];
  const proposal = { ...stale, work };
  const both = await Promise.all([post("scout", proposal), post("scout", proposal)]);
  assert.deepEqual(both.map(r => r.duplicate).sort(), [false, true]);
  await post("critic", proposal, 409);
  await post("critic", { action: "brief", work }, 404);
  const first = write("claim", work, 1);
  await post("scout", first);
  await post("critic", write("claim", work, 2), 409);
  await restart({ elapsed: 16 * 60_000, offline: true });
  await post("critic", discover, 503);
  await post("critic", stale, 503);
  assert.equal((await post("scout", proposal)).duplicate, true);
  assert.equal((await post("scout", first)).duplicate, true);
  const item = (await post("critic", { action: "list" })).items[0];
  assert.ok(item.expired && item.claimable);
  assert.deepEqual((await post("scout", { action:"related", match:{ mine:true } })).items, []);
  assert.equal((await inbox("critic")).notices[0].reason, "reclaim");
  const claimId = first.requestId;
  await post("scout", write("finish", work, 2, { claimId }), 409);
  await post("scout", write("handoff", work, 2, { claimId, text: "Late" }), 409);
  const second = write("claim", work, 2);
  await post("critic", second);
  for (let version = 3; version < 15; version++)
    await post("scout", write("message", work, version, { text: "Check " + version }));
  const page = await post("critic", { action: "read", work });
  assert.equal(page.next, 12);
  const tail = await post("critic", { action: "read", work, after: page.next });
  assert.deepEqual(tail.events.map(event => event.version), [13, 14, 15]);
  assert.equal(tail.next, null);
  await post("critic", write("finish", work, 15, { claimId: second.requestId }));
  assert.equal((await post("scout", { action: "read", work })).outcome.withinProposedLimit, true);
});

// The timestamped reviewed import and the evaluator rows below exist only
// in this synthetic D1. No public record or research execution is implied.
async function panelFixture(t, change = {}) {
  const api = await boot(t, false, false, ["migrations/0001_hypotheses.sql", "migrations/0004_claims.sql"]);
  let packet = JSON.parse(await readFile(new URL("./fixtures/panel-handoff.json", import.meta.url), "utf8"));
  const activity = {
    schema: "lupine.public_research_activity.v1", id: "elastic-cohort-01-v1", activityId: "elastic-cohort-01",
    evidenceKind: "archived_analysis", state: "completed", verification: "source_checked",
    title: "Synthetic archive fixture", summary: "Source comparison fixture only.",
    observedAt: "2026-01-01T00:00:00.000Z", reviewedAt: "2026-01-02T00:00:00.000Z",
    datasets: [], findings: [], limitations: ["No identity or ledger link established."],
    nextStep: "Check source compatibility.",
    sources: [{ label: "Archive", url: packet.proposed_review.archive }, { label: "Replay", url: packet.proposed_review.replay }],
    hashes: [{ label: "Archive", sha256: "421dc04b089addfae01c1d0a79327b102e2b189b764499bf10199130d8333ac5" },
      { label: "Replay", sha256: "7f9ddfa6b4a33d90422d1cdfb2d7155a52a2b95da08959fbfd9a595042d6d463" }],
    repositoryLinks: [], releaseLinks: [], supersedes: null, correctionReason: null, ...change,
  };
  const pin = row => ({ id: row.id, sha256: sha(JSON.stringify(row)) });
  const policy = { kind: "pinned", activityId: activity.activityId, versions: [pin(activity)], panelReview: "ag-c11-v1" };
  const db = await api.db();
  const { hypothesis_id: id, test_name: name, claim_id, created_at } = packet;
  const title = "MACE and CHGNet have orthogonal error directions on Ag/Nb/Pd";
  const elements = ["Ag", "Nb", "Pd"], models = ["mace-mp-0", "chgnet"], properties = ["C11", "C12", "C44"];
  await db.prepare("INSERT INTO hypotheses (id,title,status,created_at,updated_at,agent_id) VALUES (?,?,'proposed',?,?,'private-marker')")
    .bind(id, title, created_at, created_at).run();
  const inputs = [100, 101].map((n, i) => ["DO-NOT-PROJECT-" + i, "Ag", "chgnet", null, null, "C11", 110, n, "GPa"]);
  for (const row of inputs) await db.prepare(`INSERT INTO records
    (record_id,element,potential_id,potential_label,pair_style,property,reference,predicted,unit)
    VALUES (?,?,?,?,?,?,?,?,?)`).bind(...row).run();
  const receipt = () => ({ hypothesis_id: id, test_name: name, confidence: null, descriptive_only: true,
    tested_hypotheses: [], elements, models, properties, n_records: 0, verdict: "insufficient_data",
    reason: "conflicting measurements: Ag/C11/chgnet",
    inputs_sha256: sha(JSON.stringify(["elastic-complete-cases-v2", properties, { title, name, elements, models }, inputs])) });
  const attempt = async key => (await api.db()).prepare(`INSERT INTO claims
    (claim_id, agent_id, claim_type, claim_data, evidence_ids, created_at, description, status)
    VALUES (?, 'glim-think:auto-evaluator', 'HypothesisEvaluationAbstention', ?, '[]', ?, 'DO-NOT-PROJECT', 'proposed')`)
    .bind(key, JSON.stringify(receipt()), created_at).run();
  await attempt(claim_id);
  if (panelCli) {
    const cli = spawnSync("python3", ["-B", "-c", `
from test_glim_preview import GlimReview, H
import json, sys
packet, http = GlimReview().invoke(["hypothesis","review",H], json.load(sys.stdin))
http.assert_called_once_with("GET", "https://fixture.invalid/hypotheses/" + H)
print(json.dumps(packet))
`], { cwd: join(import.meta.dirname, "../../../tools"), encoding: "utf8",
      env: { PATH: process.env.PATH }, input: JSON.stringify(await api.detail(id)) });
    assert.equal(cli.status, 0, cli.stderr);
    const actual = JSON.parse(cli.stdout);
    assert.deepEqual(actual, packet);
    packet = actual;
  }
  const prepare = (input = packet) => api.boardStep("scout", "reviewHandoff", input);
  const submit = (actor, command, opts) => api.boardStep(actor, "submit", command, opts);
  return { ...api, activity, policy, pin, packet, prepare, submit, attempt, receipt, inputs, title };
}

test("CLI panel handoff fences two agents, recovered commands, private authorship and independent dissent", async t => {
  const { activity, policy, packet, prepare, submit, post, seedActivity, restart, boardStep: step, receipt, inbox, detail } = await panelFixture(t);
  const revision = "b043c50b8a2b50a7244752d7b0edcfac9b107aa5";
  for (const [i, path] of ["docs/science/elastic-cohorts.md", "tools/elastic-cohorts.mjs"].entries()) {
    const pinned = spawnSync("git", ["--no-lazy-fetch", "cat-file", "blob", revision + ":" + path]);
    if (pinned.status !== 0)
      assert.equal(spawnSync("git", ["rev-parse", "--is-shallow-repository"], { encoding: "utf8" }).stdout.trim(), "true");
    const bytes = pinned.status === 0 ? pinned.stdout : await readFile(join(import.meta.dirname, "../../..", path));
    assert.equal(sha(bytes), activity.hashes[i].sha256);
    assert.ok(activity.sources[i].url.endsWith(revision + "/" + path));
  }
  for (const input of [{ ...packet, actor: "agent:critic" }, { ...packet, state: "descriptive_measurement" },
    { ...packet, claim_id: "DO-NOT-PROJECT" }, { ...packet, created_at: "2099-01-01T00:00:00.000Z" },
    { ...packet, first_gap: { ...packet.first_gap, element: "Pd" } },
    { ...packet, proposed_review: { ...packet.proposed_review, replay: "https://fixture.invalid/" } },
    { ...packet, proposed_review: { ...packet.proposed_review, status: "completed" } }])
    assert.deepEqual(await prepare(input), { status: "ineligible", calls: [] });
  await seedActivity(activity);
  assert.equal((await prepare()).status, "unavailable"); // indexed alone lacks this scope
  await restart({ policy: { ...policy, panelReview: undefined } });
  assert.equal((await prepare()).status, "unavailable"); // existing archive-only pin
  assert.equal((await post("scout", { action: "discover", query: { kind: "activity", id: activity.id } })).items.length, 1);
  await restart({ policy });
  // Same isolate, no restart in between. A public handler must not leave
  // request-bound storage proxies behind for the private service binding.
  if (panelCli) assert.equal((await detail(packet.hypothesis_id)).latest_test.claim_id, packet.claim_id);
  const candidate = await prepare();
  assert.equal(candidate.status, "candidate");
  assert.deepEqual(candidate.calls, ["discover"]);
  const { work, archiveSha256, query } = candidate.proposal;
  const offer = { ...candidate.proposal, requestId: randomUUID() };
  assert.doesNotMatch(JSON.stringify(offer), /auto_eval|not_run|created_at/);
  await post("copy", offer, 403);
  await post("unknown", offer, 403);
  await post("visitor", offer, 403);
  await post("scout", { ...offer, actor: "agent:critic" }, 400);
  await post("scout", { ...offer, plan: { ...offer.plan, hypothesis: "Choose one." } }, 409);
  await post("scout", { ...offer, query: { ...query, attemptSha256: "0".repeat(64) } }, 409);
  const plain = { kind: "activity", id: activity.id };
  const [ordinary] = (await post("scout", { action: "discover", query: plain })).items;
  await post("scout", { ...offer, work: ordinary.work, query: plain, archiveSha256: undefined }, 409);
  assert.equal((await submit("scout", offer, { drop: true })).status, "unconfirmed");
  await restart({ policy, offline: true });
  assert.equal((await submit("scout", offer)).duplicate, true);
  await restart({ policy });
  assert.equal((await prepare()).status, "existing");
  await post("critic", offer, 409);
  await post("scout", write("claim", work, 1), 409);
  const claim = write("claim", work, 1, { archiveSha256 });
  assert.equal((await submit("scout", claim)).version, 2);
  assert.equal((await submit("critic", write("claim", work, 2, { archiveSha256 }))).status, "conflict");
  const review = { finding: "PRIVATE fixture. Missing checkpoint receipts leave provenance unresolved.", cites: [0, 1] };
  const finish = (claimId, version) => write("finish", work, version, { claimId, archiveSha256, review });
  assert.equal((await post("scout", finish(claim.requestId, 2), 409)).error, "independent_review_required");
  const pass = write("handoff", work, 2, { archiveSha256, claimId: claim.requestId, text: "PRIVATE inspect the units.", cites: [0] });
  await submit("scout", pass);
  await restart({ policy, offline: true });
  const history = await step("critic", "resume", work);
  assert.equal(history.freshness, "unavailable");
  assert.equal(history.events[2].text, pass.text);
  const accept = write("claim", work, 3, { archiveSha256 });
  assert.equal((await submit("critic", accept)).gate.status, "unknown");
  await restart({ policy });
  const [notice] = (await inbox("critic")).notices;
  assert.equal(notice.reason, "handoff");
  assert.equal(notice.work, work);
  assert.equal((await step("critic", "resume", notice.work)).freshness, "current");
  const pair = await Promise.all([submit("critic", accept), submit("critic", accept)]);
  assert.deepEqual(pair.map(r => r.duplicate).sort(), [false, true]);
  await restart({ policy });
  assert.equal((await step("critic", "mine")).items[0].work, work);
  assert.equal((await step("critic", "resume", work)).lease.claimId, accept.requestId);
  assert.equal((await step("scout", "resume", work)).lease, undefined);
  const raw = await post("scout", { action: "read", work });
  assert.equal(raw.lease, undefined);
  assert.ok(!JSON.stringify(raw).includes(accept.requestId));
  await post("scout", finish(claim.requestId, 4), 409);
  await post("critic", { ...finish(accept.requestId, 4), review: { ...review, cites: [1] } }, 400);
  const done = finish(accept.requestId, 4);
  assert.equal((await submit("critic", done, { drop: true })).status, "unconfirmed");
  await restart({ policy, offline: true });
  assert.deepEqual(await submit("critic", done), { calls: ["finish"], status: "saved", work, version: 5, duplicate: true });
  await restart({ policy, swap: true });
  const dispute = write("disagree", work, 5, { archiveSha256, finishVersion: 5, cites: [0, 1],
    finding: "PRIVATE first blocker does not identify the ledger cohort." });
  await post("scout", dispute, 409); // finisher's capability under a different alias
  await restart({ policy, swap: true });
  await post("critic", dispute, 409);
  assert.equal((await submit("referee", dispute)).version, 6);
  await restart({ policy, revoke: true });
  await post("scout", offer, 403);
  const page = await step("critic", "resume", work);
  assert.deepEqual(page.events.map(e => e.actor), ["agent:scout","agent:scout","agent:scout","agent:critic","agent:critic","agent:referee"]);
  assert.deepEqual(page.outcome, { kind: "agent_review", ...review });
  assert.equal((await step("critic", "assess", work)).reason, "disputed");
  assert.ok(!JSON.stringify(page).includes(receipt().inputs_sha256));
  assert.doesNotMatch(JSON.stringify(page), /auto_eval|private-marker/);
  assert.deepEqual(await post("critic", { action: "brief", work }), { publicActivity: activity });
  await post("critic", { action: "brief", work, comparison: true }, 400);
});

test("CLI panel decisions recheck the active attempt, input identity and approved archive across restarts", async t => {
  const { activity, policy, packet, prepare, submit, post, seedActivity, restart, boardStep: step,
    receipt, db, inputs, title, attempt, pin, inbox, trail } = await panelFixture(t);
  await restart({ policy });
  assert.equal((await prepare()).status, "unavailable"); // no reviewed import
  await seedActivity(activity);
  const { proposal } = await prepare();
  const { work, archiveSha256 } = proposal;
  const offer = { ...proposal, requestId: randomUUID() };
  const update = async (sql, ...values) => (await db()).prepare(sql).bind(...values).run();
  const rewrite = (extra, refs = "[]") => update("UPDATE claims SET claim_data=?, evidence_ids=? WHERE claim_id=?",
    JSON.stringify({ ...receipt(), ...extra }), refs, packet.claim_id);
  const status = (state, label = title) => update("UPDATE hypotheses SET status=?, title=? WHERE id=?",
    state, label, packet.hypothesis_id);
  await status("refuted");
  assert.equal((await prepare()).status, "stale_attempt");
  await post("scout", offer, 409);
  await status("testing", title + " changed");
  assert.equal((await prepare()).status, "stale_attempt");
  await status("testing");
  assert.equal((await submit("scout", offer)).version, 1);
  const lease = write("claim", work, 1, { archiveSha256 });
  await update("UPDATE claims SET agent_id=? WHERE claim_id=?", "DO-NOT-PROJECT", packet.claim_id);
  assert.equal((await submit("critic", lease)).gate.reason, "stale_attempt");
  await update("UPDATE claims SET agent_id='glim-think:auto-evaluator' WHERE claim_id=?", packet.claim_id);
  for (const [fields, refs] of [[{}, '["DO-NOT-PROJECT"]'], [{ n_records: 1 }], [{ metrics: {} }],
    [{ models: ["chgnet"] }], [{ verdict: "measured" }], [{ reason: "missing: Ag/chgnet/C11" }]]) {
    await rewrite(fields, refs);
    assert.equal((await submit("critic", lease)).gate.reason, "stale_attempt");
  }
  await rewrite({});
  await restart({ policy, swap: true }); // same proposer capability under the other alias
  assert.equal((await submit("critic", lease)).version, 2);
  const finish = claimId => write("finish", work, 2, { claimId, archiveSha256,
    review: { finding: "PRIVATE unresolved source identity.", cites: [0, 1] } });
  assert.equal((await post("critic", finish(lease.requestId), 409)).error, "independent_review_required");
  await restart({ policy, swap: true });
  const claim = write("claim", work, 2, { archiveSha256 });
  assert.equal((await submit("critic", claim)).version, 3);
  const done = { ...finish(claim.requestId), version: 3 };
  const { response, calls } = await raceHead(options => restart({ policy, ...options }),
    () => submit("critic", done), () => update("UPDATE records SET predicted=? WHERE record_id=?", 102, inputs[1][0]));
  assert.equal(calls, 2);
  assert.equal(response.gate.reason, "stale_attempt");
  inputs[1][7] = 102;
  await rewrite({}); // even a reproduced replacement under the same key cannot revive that work
  const replacement = await prepare();
  assert.equal(replacement.status, "candidate");
  assert.notEqual(replacement.proposal.work, work);
  assert.equal((await submit("critic", done)).gate.reason, "stale_attempt");
  assert.equal((await step("scout", "resume", work)).freshness, "stale_attempt");
  assert.equal((await step("critic", "assess", work)).reason, "stale_attempt");
  assert.equal((await step("scout", "scan")).items[0].next, "stale_attempt");
  assert.equal((await inbox("scout")).notices[0].reason, "stale_attempt");
  assert.equal((await trail("scout", { work })).items[0].freshness, "stale_attempt");
  assert.equal((await post("critic", { action: "read", work })).version, 3);
  assert.equal((await submit("critic", claim)).duplicate, true);
  const later = packet.claim_id.slice(0, -1) + "2";
  await attempt(later); // same UTC timestamp, ordered by rowid
  assert.equal((await prepare()).status, "stale_attempt");
  await post("critic", { ...replacement.proposal, requestId: randomUUID() }, 409);
  const fresh = await prepare({ ...packet, claim_id: later });
  assert.notEqual(fresh.proposal.work, replacement.proposal.work);
  await submit("scout", { ...fresh.proposal, requestId: randomUUID() });
  const correction = { ...activity, id: "elastic-cohort-01-v2", supersedes: activity.id,
    correctionReason: "Synthetic amendment", reviewedAt: "2026-01-03T00:00:00.000Z" };
  await seedActivity(correction);
  assert.equal((await step("scout", "resume", fresh.proposal.work)).freshness, "unavailable");
  await restart({ policy: { ...policy, versions: [...policy.versions, pin(correction)] } });
  assert.equal((await prepare({ ...packet, claim_id: later })).status, "superseded");
  assert.equal((await step("critic", "resume", fresh.proposal.work)).freshness, "superseded");
  assert.equal((await submit("critic", write("claim", fresh.proposal.work, 1, { archiveSha256 }))).gate.reason, "superseded");
  const notices = (await step("scout", "scan")).items.map(item => item.notice);
  assert.deepEqual(notices.map(n => n.affected).sort(), [work, fresh.proposal.work].sort());
  const [first, second] = await Promise.all(notices.map(n => step("critic", "compare", n)));
  assert.equal(first.status, "compared");
  assert.equal(first.to.work, second.to.work);
  assert.notEqual(first.from.work, second.from.work);
  assert.doesNotMatch(JSON.stringify(first), /attemptSha256|panelSnapshot|auto_eval|DO-NOT-PROJECT/);
  assert.equal((await step("critic", "compare", { ...notices[0], replacement: work })).status, "refresh");
  const revisit = delta => write("revisit", delta.to.work, undefined, { archiveSha256: delta.to.archiveSha256,
    revisits: delta.revisits, plan: { kind: "activity", hypothesis: "Does the correction identify the missing units?",
      falsifier: "Keep unresolved without a source receipt.", cites: [0] } });
  assert.equal((await submit("critic", revisit(first))).version, 1);
  assert.equal((await submit("scout", revisit(second))).status, "conflict");
  const next = await step("scout", "resume", first.to.work);
  assert.equal(next.freshness, "current");
  assert.equal(next.source.attemptSha256, undefined);
  assert.deepEqual(next.revisits, first.revisits);
  assert.equal((await submit("scout", offer)).duplicate, true);
});

test("CLI panel preserves legacy history and fences dependents without blocking unrelated work", async t => {
  const { activity, policy, packet, prepare, submit, post, seedActivity, restart, boardStep: step, attempt } = await panelFixture(t);
  await seedActivity(activity);
  const [old] = (await post("scout", { action: "discover", query: { kind: "activity", id: activity.id } })).items;
  await restart({ policy, legacy: { work: old.work, source: old.source, proposedBy: "agent:scout", version: 1,
    state: "proposed", plan: { kind: "activity", hypothesis: "Archive comparison.", falsifier: "Check units.", cites: [0] } } });
  const historical = await step("critic", "resume", old.work);
  assert.equal(historical.freshness, "stale_attempt");
  assert.equal(historical.claimable, false);
  assert.deepEqual(await post("critic", { action: "brief", work: old.work }), { publicActivity: activity });
  assert.equal((await post("critic", write("claim", old.work, 1), 409)).gate.reason, "stale_attempt");
  const { proposal } = await prepare();
  const { work, archiveSha256 } = proposal;
  assert.notEqual(old.work, work);
  await submit("scout", { ...proposal, requestId: randomUUID() });
  const claim = write("claim", work, 1, { archiveSha256 });
  await submit("critic", claim);
  const finish = write("finish", work, 2, { archiveSha256, claimId: claim.requestId,
    review: { finding: "No ledger provenance available.", cites: [0, 1] } });
  assert.equal((await submit("critic", finish)).version, 3);
  // Prepare linked and unrelated synthetic records under the existing
  // indexed fixture. It cannot authorize the panel itself.
  await restart();
  const create = async (query, dependsOn) => {
    const [record] = (await post("critic", { action: "discover", query })).items;
    await post("critic", write("propose", record.work, undefined, { query, plan, dependsOn }));
    return record.work;
  };
  const linked = await create(source, work);
  const other = await create({ kind: "elastic", element: "Cu", recordId: "fixture-cu" });
  await restart({ policy });
  assert.equal((await step("critic", "assess", linked)).status, "clear");
  await attempt(packet.claim_id.slice(0, -1) + "3");
  assert.deepEqual((await post("critic", write("claim", linked, 1), 409)).gate,
    { status: "blocked", reason: "stale_attempt", affected: work });
  const page = await step("critic", "affected");
  assert.deepEqual(page.unknown, [{ work: linked, affected: work, reason: "stale_attempt" }]);
  assert.deepEqual(page.items, []);
  assert.equal((await post("critic", write("claim", other, 1))).version, 2);
  assert.equal((await submit("critic", finish)).duplicate, true);
  assert.equal((await step("critic", "resume", work)).outcome.finding, finish.review.finding);
});

test("CLI panel rejects a pinned lookalike and refuses to truncate an over-budget cohort", async t => {
  const { activity, policy, seedActivity, restart, prepare, db } = await panelFixture(t);
  await seedActivity(activity);
  await restart({ policy });
  const ledger = await db();
  await ledger.batch(Array.from({ length: 63 }, (_, i) => ledger.prepare(
    "INSERT INTO records(record_id,element,potential_id,property,reference,predicted,unit) VALUES (?, 'Ag','chgnet','C11',110,101,'GPa')"
  ).bind("duplicate-" + i)));
  assert.equal((await prepare()).status, "unavailable");
  const fake = await panelFixture(t, { hashes: [{ label: "Archive", sha256: "1".repeat(64) },
    { label: "Replay", sha256: activity.hashes[1].sha256 }] });
  await fake.seedActivity(fake.activity);
  await fake.restart({ policy: fake.policy });
  assert.equal((await fake.prepare()).status, "unavailable");
});

test("FCC replay connects reviewed evidence, fenced handoff, dissent and assigned work after restart", async t => {
  const { alloy } = await import("../src/alloy.ts");
  const { work, activity, archiveSha256, plan: question } = alloy.record;
  const api = await boot(t);
  const { post, boardStep: step, restart, seedActivity } = api;
  const query = { kind: "activity", id: activity.id };
  const submit = (actor, command, opts) => step(actor, "submit", command, opts);
  assert.equal((await step("scout", "study")).status, "not_indexed");
  await seedActivity(activity);
  const candidate = await step("scout", "study");
  assert.deepEqual(candidate, { calls: ["discover"], status: "candidate",
    proposal: { action: "propose", work, archiveSha256, query, plan: question } });
  const offer = { ...candidate.proposal, requestId: randomUUID() };
  for (const agent of ["copy","visitor","unknown"]) await post(agent, offer, 403);
  for (const patch of [{ archiveSha256: undefined }, { archiveSha256: "0".repeat(64) },
    { plan: { ...question, falsifier: "Always accept" } }, { work: "0".repeat(64) }]) {
    assert.deepEqual(await submit("scout", { ...offer, ...patch }, { status: 503 }), { calls: [] });
    await post("scout", { ...offer, ...patch }, 409);
  }
  assert.deepEqual(await submit("scout", { ...offer, query: source }, { status: 503 }), { calls: [] });
  assert.equal((await submit("scout", offer, { drop: true })).status, "unconfirmed");
  assert.equal((await submit("scout", offer)).duplicate, true);
  assert.equal((await step("critic", "study")).status, "existing");
  assert.equal((await submit("critic", { ...offer, requestId: randomUUID() })).status, "conflict");
  const [{ work: linked }] = (await post("critic", { action: "discover", query: source })).items;
  await post("critic", write("propose", linked, undefined, { dependsOn: work, query: source, plan }));
  const dependent = write("claim", linked, 1);
  assert.equal((await post("critic", dependent, 409)).gate.reason, "pending");
  const claim = write("claim", work, 1, { archiveSha256 });
  await submit("scout", claim);
  assert.equal((await step("scout", "mine")).items[0].work, work);
  const handoff = write("handoff", work, 2, { claimId: claim.requestId, archiveSha256,
    text: "PRIVATE check the second step against each code.", cites: [0, 1] });
  await submit("scout", handoff);
  await restart({ offline: true });
  assert.equal((await step("critic", "study")).status, "unavailable");
  const history = await step("critic", "resume", work);
  assert.equal(history.freshness, "unavailable");
  assert.equal(history.events[2].text, handoff.text);
  assert.equal(history.lease, undefined);
  assert.deepEqual({ kind: history.source.kind, ...history.plan }, question);
  const accept = write("claim", work, 3, { archiveSha256 });
  assert.equal((await submit("critic", accept)).gate.status, "unknown");
  await restart();
  const racing = await Promise.all([submit("critic", accept), submit("critic", accept)]);
  assert.deepEqual(racing.map(x => x.duplicate).sort(), [false, true]);
  const review = { finding: "PRIVATE no common checkpoint increased twice. The counts differ by reference.", cites: [0, 1, 4] };
  const finish = write("finish", work, 4, { claimId: accept.requestId, review, archiveSha256 });
  await post("scout", { ...finish, claimId: claim.requestId }, 409);
  await post("critic", { ...finish, review: { ...review, cites: [6] } }, 400);
  assert.equal((await submit("critic", finish)).version, 5);
  await post("critic", dependent);
  const challenge = write("disagree", work, 5, { archiveSha256, finishVersion: 5, cites: [0, 2],
    finding: "PRIVATE keep the sensitivity stress test distinct from the count at the published means." });
  await post("critic", challenge, 409);
  await submit("referee", challenge);
  await restart({ revoke: true });
  await post("scout", offer, 403);
  const reopened = await step("critic", "resume", work);
  assert.deepEqual(reopened.outcome, { kind: "agent_review", ...review });
  assert.deepEqual(reopened.events.map(e => e.actor), ["agent:scout", "agent:scout", "agent:scout",
    "agent:critic", "agent:critic", "agent:referee"]);
  assert.equal(reopened.finishVersion, 5);
  assert.equal((await post("critic", write("finish", linked, 2,
    { claimId: dependent.requestId }), 409)).gate.reason, "disputed");
  const [notice] = (await impacts(api, "critic")).items;
  assert.equal(notice.origin.archiveSha256, archiveSha256);
  const task = assign(notice, "agent:critic");
  assert.equal((await submit("referee", task)).status, "saved");
  assert.equal((await submit("referee", task)).duplicate, true);
  const handout = await post("critic", { action: "brief", work, comparison: true });
  assert.deepEqual(handout, { publicComparison: alloy.record, publicBenchmark: alloy.evidence,
    comparisonSha256: sha(JSON.stringify(alloy.record)) });
  assert.doesNotMatch(JSON.stringify(handout), /PRIVATE|agent:|claimId|requestId|dispute/);
  const cli = spawnSync(process.execPath, ["tools/alloy-packet.mjs"]);
  assert.equal(cli.status, 0);
  assert.equal(cli.stdout.toString(), JSON.stringify(handout.publicComparison));
  t.diagnostic(JSON.stringify({ study: alloy.material, events: reopened.events.length,
    comparisonSha256: handout.comparisonSha256, negative: handout.publicComparison.replay.result }));
});

test("FCC replay rejects a substituted activity or obsolete proposal, including under pinned-only grants", async t => {
  const { alloy } = await import("../src/alloy.ts");
  const { activity, archiveSha256, work } = alloy.record;
  const { boardStep: step, seedActivity, restart } = await boot(t);
  await seedActivity(activity);
  await restart({ policy: pins });
  assert.equal((await step("scout", "study")).status, "unavailable");
  const policy = { kind: "pinned", activityId: activity.activityId, versions: [{ id: activity.id, sha256: archiveSha256 }] };
  await restart({ policy });
  const { proposal } = await step("scout", "study");
  assert.equal(proposal.work, work);
  await seedActivity({ ...activity, id: "synthetic-fcc-revision", supersedes: activity.id,
    correctionReason: "Synthetic supersession control.", reviewedAt: new Date(Date.parse(activity.reviewedAt) + 1).toISOString() });
  const command = { ...proposal, requestId: randomUUID() };
  assert.equal((await step("scout", "submit", command)).status, "unconfirmed");
  await restart();
  assert.equal((await step("scout", "submit", command)).status, "conflict");
  const other = await boot(t);
  await other.seedActivity({ ...activity, findings: ["Synthetic replacement at the same ID."] });
  assert.equal((await other.boardStep("scout", "study")).status, "mismatch");
  await other.post("scout", command, 409);
});
