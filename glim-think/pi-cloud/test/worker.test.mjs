import assert from "node:assert/strict";
import { generateKeyPairSync, randomUUID, sign } from "node:crypto";
import { join } from "node:path";
import { test } from "node:test";
import { setTimeout as delay } from "node:timers/promises";
import { build } from "esbuild";
import { convertV4MiniflareOptions, Miniflare, Response } from "miniflare";

const origin = "https://pi.example";
const issuer = "https://pi-test.cloudflareaccess.com";
const email = "operator@example.test";
const audience = "pi-test";

// A disposable issuer exercises the production Access signature and claim checks.
function accessFixture() {
  const { privateKey, publicKey } = generateKeyPairSync("rsa", { modulusLength: 2048 });
  const jwk = { ...publicKey.export({ format: "jwk" }), kid: "test" };
  const encode = obj => Buffer.from(JSON.stringify(obj)).toString("base64url");
  function jwt(overrides = {}) {
    const claims = { email, aud: [audience], iss: issuer, exp: Math.floor(Date.now() / 1000) + 300,
      sub: "operator", type: "app", ...overrides };
    const data = encode({ alg: "RS256", kid: jwk.kid }) + "." + encode(claims);
    return data + "." + sign("sha256", Buffer.from(data), privateKey).toString("base64url");
  }
  return { jwk, jwt };
}

// Adapt the fake service binding to the Workers AI run() interface. Keep the
// actual HTTP router, Access verifier, Pi/Roam classes, SQLite and Pi SDK.
const entry = `
  export { default, RoamBox, RoamInference } from "./worker.ts";
  import { PiChat as Chat } from "./worker.ts";
  export class PiChat extends Chat {
    constructor(ctx, env) {
      const run = async (model, input, { signal }) => {
        const res = await env.AI.fetch("https://fixture.invalid/", {
          method: "POST", body: JSON.stringify({ model, input }), signal,
        });
        return res.json();
      };
      super(ctx, { ...env, AI: { run } });
    }
  }
`;

async function boot(t) {
  const { outputFiles } = await build({
    stdin: { contents: entry, resolveDir: join(import.meta.dirname, "../src") },
    bundle: true, write: false, platform: "browser", conditions: ["workerd", "worker"],
    format: "esm", target: "esnext", external: ["cloudflare:*", "node:*"],
  });
  const { jwk, jwt } = accessFixture();
  const calls = [];
  const outbound = [];
  const worker = new Miniflare(convertV4MiniflareOptions({
    name: "pi-test", script: outputFiles[0].text, modules: true, cf: false, compatibilityDate: "2026-12-01",
    durableObjects: {
      PI: { className: "PiChat", useSQLite: true },
      ROAM: { className: "RoamBox", useSQLite: true },
    },
    bindings: {
      PI_CLOUD_ORIGIN: origin, CF_ACCESS_TEAM_DOMAIN: "pi-test", CF_ACCESS_AUD: audience, ADMIN_EMAIL: email,
    },
    outboundService(request) {
      if (request.method === "GET" && request.url === issuer + "/cdn-cgi/access/certs")
        return Response.json({ keys: [jwk] });
      outbound.push(request.url);
      return new Response(null, { status: 403 });
    },
    serviceBindings: {
      async AI(request) {
        const call = await request.json();
        calls.push(call);
        const message = { role: "assistant", content: "reply " + calls.length };
        if (call.input.messages.at(-1).content === "unexpected tool") message.tool_calls = [{ type: "function" }];
        return Response.json({ choices: [{ message, finish_reason: "stop" }] });
      },
    },
  }));
  t.after(async () => {
    await worker.dispose();
    assert.deepEqual(outbound, []);
  });
  const valid = jwt();
  async function request(path, body, status = 200, { token = valid, source = origin, headers = {}, host = origin } = {}) {
    const res = await worker.dispatchFetch(host + path, {
      method: body ? "POST" : "GET",
      headers: {
        ...(source && { Origin: source }), ...(token && { "Cf-Access-Jwt-Assertion": token }),
        "Content-Type": "application/json", ...headers,
      },
      body: body && JSON.stringify(body),
    });
    const raw = await res.text();
    assert.equal(res.status, status, path + " " + raw.slice(0, 160));
    assert.match(res.headers.get("cache-control"), /no-store/);
    return res.headers.get("content-type")?.includes("application/json") ? JSON.parse(raw) : raw;
  }
  return { jwt, calls, request, worker };
}

test("Access and same-origin checks run before either Durable Object starts", async t => {
  const { jwt, calls, request, worker } = await boot(t);
  for (const url of ["/", "/rhizo", "/chord"]) await request(url, undefined, 403, { token: null });
  for (const options of [
    { token: null }, { token: accessFixture().jwt() }, { token: jwt({ email: "other@example.test" }) },
    { token: jwt({ aud: "other" }) }, { token: jwt({ iss: "https://other.example" }) },
    { token: jwt({ exp: 1 }) }, { token: jwt({ sub: "" }) }, { token: jwt({ common_name: "service" }) },
    { token: jwt({ nbf: Math.floor(Date.now() / 1000) + 60 }) }, { token: jwt({ type: "service" }) },
    { headers: { "Cf-Access-Client-Id": "service" } }, { headers: { "X-Internal-Token": "test" } },
    { source: null }, { source: "https://other.example" },
    { source: "https://other.example", host: "https://other.example" },
  ]) {
    await request("/rhizo/open", {}, 403, options);
    await request("/rhizo/ask", { id: randomUUID(), thread: 1, text: "hello" }, 403, options);
  }
  assert.deepEqual(await worker.listDurableObjectIds("PiChat"), []);
  assert.deepEqual(await worker.listDurableObjectIds("RoamBox"), []);
  assert.deepEqual(calls, []);
  await request("/rhizo");
  const { chat, roam } = await request("/rhizo/status", {});
  assert.equal(chat.thread, 1);
  assert.equal(roam.activeUntil, null);
  assert.equal((await worker.listDurableObjectIds("RoamBox")).length, 1);
  assert.equal((await worker.listDurableObjectIds("PiChat")).length, 1);
  for (const path of ["/_p4/invite/", "/_pi-roam/invite/"]) await request(path, undefined, 403);
  await request("/rhizo/open", {}, 403); // No container is bound in this test.
  assert.deepEqual(calls, []);
});

test("Pi chat deduplicates, isolates signed subjects and starts new threads with empty context", async t => {
  const { jwt, calls, request } = await boot(t);
  const first = { thread: 1, id: randomUUID(), text: "first" };
  const state = await request("/rhizo/ask", first);
  assert.deepEqual(state.entries, [{ id: first.id, text: first.text, answer: "reply 1" }]);
  assert.deepEqual(await request("/rhizo/ask", first), state);
  await request("/rhizo/ask", { ...first, text: "different" }, 409);
  const other = await request("/rhizo/status", {}, 200, { token: jwt({ sub: "different" }) });
  assert.deepEqual(other.chat.entries, []);
  assert.equal(calls.length, 1);
  const fresh = await request("/rhizo/new", { thread: 1 });
  assert.equal(fresh.thread, 2);
  assert.deepEqual(fresh.entries, []);
  await request("/rhizo/new", { thread: 1 }, 409);
  await request("/rhizo/ask", first, 400);
  await delay(1050); // The rolling limit covers new threads too.
  const next = await request("/rhizo/ask", { thread: 2, id: first.id, text: "second" });
  assert.equal(next.entries[0].answer, "reply 2");
  assert.equal(calls.length, 2);
  assert.deepEqual(calls[1].input.messages, [{ role: "user", content: "second" }]);
  assert.ok(calls.every(({ input }) => !input.tools && !input.store && input.max_tokens <= 4096));
  assert.deepEqual((await request("/rhizo/status", {})).chat, next);
  assert.deepEqual((await request("/rhizo/status", { thread: 1 })).chat.entries, state.entries);
});

test("Pi stores a failed turn once and never forwards a tool response to the browser", async t => {
  const { calls, request } = await boot(t);
  const data = { thread: 1, id: randomUUID(), text: "unexpected tool" };
  await request("/rhizo/ask", data, 502);
  await request("/rhizo/ask", data, 409);
  await request("/rhizo/ask", { ...data, id: randomUUID() }, 409);
  assert.equal(calls.length, 1);
  const { chat } = await request("/rhizo/status", {});
  assert.deepEqual(chat.entries, [{ id: data.id, text: data.text }]);
  assert.equal((await request("/rhizo/new", { thread: 1 })).thread, 2);
});

test("a private note binds once to the verified first comparison and stays out of Pi context", async t => {
  const { benchmark, rows } = await import("../src/benchmark.ts");
  const { readFile } = await import("node:fs/promises");
  const csv = (await readFile(new URL("../../../nist_benchmark.csv", import.meta.url), "utf8")).split(/\r?\n/);
  assert.deepEqual(rows, [...csv.slice(156,159), ...csv.slice(176,179)]);
  const { jwt, calls, request } = await boot(t);
  const first = { thread: 1, id: randomUUID(), text: benchmark, benchmark: true };
  const review = { thread: 1, id: first.id, note: "Private: check an independent strain series." };
  await request("/rhizo/ask", { ...first, text: "other data" }, 409);
  await request("/rhizo/review", review, 409);
  const result = await request("/rhizo/ask", first);
  assert.equal(result.entries[0].benchmark, true);
  assert.equal(calls[0].input.messages.at(-1).content, benchmark);
  await request("/rhizo/ask", { ...first, id: randomUUID() }, 409);
  await request("/rhizo/review", review, 403, { token: null });
  await request("/rhizo/review", review, 409, { token: jwt({ sub: "other" }) });
  await request("/rhizo/review", { ...review, id: randomUUID() }, 409);
  await request("/rhizo/review", { ...review, note: "x".repeat(1001) }, 400);
  await request("/rhizo/notes", {}, 403, { token: null });
  await request("/rhizo/notes", {}, 403, { source: "https://other.example" });
  assert.deepEqual((await request("/rhizo/notes", {})).items, []);
  const saved = await request("/rhizo/review", review);
  assert.equal(saved.entries[0].review.note, review.note);
  assert.deepEqual(await request("/rhizo/review", review), saved);
  await request("/rhizo/review", { ...review, note: "overwrite" }, 409);
  assert.equal(calls.length, 1);
  await delay(1050);
  await request("/rhizo/ask", { thread: 1, id: randomUUID(), text: "What would falsify it?" });
  assert.equal(calls.length, 2);
  assert.ok(!JSON.stringify(calls).includes(review.note));
  await request("/rhizo/new", { thread: 1 });
  assert.deepEqual((await request("/rhizo/status", { thread: 1 })).chat.entries[0], saved.entries[0]);
  const item = { thread: 1, preview: review.note, savedAt: saved.entries[0].review.savedAt };
  assert.deepEqual(await request("/rhizo/notes", {}), { start: 1, end: 2, items: [item] });
  assert.deepEqual(await request("/rhizo/notes", { end: 1 }), { start: 1, end: 1, items: [item] });
  assert.deepEqual((await request("/rhizo/notes", {}, 200, { token: jwt({ sub: "other" }) })).items, []);
  for (const end of [0, 3, "1", 1.1, null]) await request("/rhizo/notes", { end }, 400);
  assert.equal(calls.length, 2);
});
