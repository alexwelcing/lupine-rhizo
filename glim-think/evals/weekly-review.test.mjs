import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { test } from "node:test";
import { weeklyReview } from "./weekly-review.mjs";

const env = { WORKER_URL: "https://worker.example", INTERNAL_TASK_TOKEN: "fixture" };
const asOf = "2026-01-08T00:00:00.000Z", now = Date.parse(asOf);
const agents = ["Causal", "GlimThinkAgent", "Literaturist", "Orchestrator", "Theorist"];
const unavailable = agent => ({ agent, status: "unavailable" });
const fallback = { coverage: "seed_fallback", groups: agents.map(unavailable) };
const empty = agents.map(agent => ({ agent, status: "empty", samples: 0, belowHalf: 0, retries: 0, overflow: false }));
const live = { ...empty[0], status: "live", samples: 500, belowHalf: 2, retries: 1 };
const run = groups => weeklyReview(env, async () => Response.json({ asOf, groups }), now);

test("one authenticated read with an armed legacy evolver, stable order, allowlisted fields only", async () => {
  const calls = [];
  const groups = [live, { ...empty[1], status: "stale" }, ...empty.slice(2)];
  const report = await weeklyReview({ ...env, EVOLVER_ENABLED: "true" }, async (url, options) => {
    calls.push([url.href, options]);
    return Response.json({ asOf, explanation: "private",
      groups: groups.map(g => ({ ...g, trace_id: "private", prompt: "private" })).reverse() });
  }, now);
  assert.equal(calls.length, 1);
  const [[url, options]] = calls;
  assert.equal(url, "https://worker.example/admin/evals/weekly");
  assert.equal(options.method, "GET");
  assert.equal(options.redirect, "error");
  assert.deepEqual(options.headers, { "X-Internal-Token": env.INTERNAL_TASK_TOKEN });
  assert.equal(options.body, undefined);
  assert.deepEqual(report, { asOf, coverage: "complete", groups });
});

test("empty, overflow, partial failure and registry-only fallback stay distinct", async () => {
  assert.deepEqual(await run(empty), { asOf, coverage: "complete", groups: empty });
  const capped = [{ ...live, overflow: true }, ...empty.slice(1)];
  assert.deepEqual(await run(capped), { asOf, coverage: "truncated", groups: capped });
  const partial = [...capped.slice(0, 4), unavailable("Theorist")];
  assert.deepEqual(await run(partial), { asOf, coverage: "partial_failure", groups: partial });
  assert.deepEqual(await run(agents.map(unavailable)), fallback);
});

test("fail closed on duplicate, omitted or unknown groups and inconsistent counts", async () => {
  for (const change of [
    { agent: "private" }, { agent: agents[1] }, { status: "stale" }, { status: "unknown" },
    { samples: 501 }, { samples: 1, overflow: true }, { retries: -1 }, { belowHalf: 501 }, { overflow: "yes" },
  ]) assert.deepEqual(await run([{ ...live, ...change }, ...empty.slice(1)]), fallback);
  assert.deepEqual(await run(empty.slice(1)), fallback);
});

test("missing access, insecure URLs, stale envelopes, raw pages and network failures never expose errors", async () => {
  let calls = 0;
  const request = async () => { calls++; return Response.json({ asOf, groups: empty }); };
  for (const change of [{ INTERNAL_TASK_TOKEN: " " }, { WORKER_URL: "http://worker.example" },
    { WORKER_URL: "https://user:private@worker.example" }])
    assert.deepEqual(await weeklyReview({ ...env, ...change }, request, now), fallback);
  assert.equal(calls, 0);
  assert.deepEqual(await weeklyReview(env, request, now + 300001), fallback);
  for (const response of [new Response("private", { status: 403 }), new Response("<html>private"),
    Response.json({ rows: [{ agent_class: "private" }] }), new Response(null, { status: 503 })])
    assert.deepEqual(await weeklyReview(env, async () => response, now), fallback);
  assert.deepEqual(await weeklyReview(env, async () => { throw Error("private"); }, now), fallback);
});

test("unconfigured scheduled entry point exits nonzero with a roster and no score columns", () => {
  const result = spawnSync(process.execPath, [fileURLToPath(new URL("weekly-review.mjs", import.meta.url))],
    { env: {}, encoding: "utf8" });
  assert.equal(result.status, 1);
  assert.match(result.stdout, /seed_fallback/);
  assert.match(result.stdout, /Causal/);
  assert.doesNotMatch(result.stdout, /samples|belowHalf|retries/);
  assert.match(result.stderr, /No measurements/);
});
