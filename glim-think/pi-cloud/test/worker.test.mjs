import assert from "node:assert/strict";
import { generateKeyPairSync, randomUUID, sign } from "node:crypto";
import { join } from "node:path";
import { test } from "node:test";
import { setTimeout as delay } from "node:timers/promises";
import { launch } from "./browser.mjs";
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

// The fixture replaces just the container ports. Run the real lease,
// outbound interceptor, signed operator and shared Google meter.
const googleEntry = `
  export { default, PiChat, RoamInference } from "./worker.ts";
  import { RoamBox as Box } from "./worker.ts";
  export class RoamBox extends Box {
    constructor(ctx, env) {
      const container = {
        images: { base: "fixture" }, running: false,
        start({env, enableInternet}) {
          if (enableInternet || Object.keys(env).some(k => k.includes("GOOGLE"))) throw Error();
          this.running = true;
        },
        async setInactivityTimeout() {},
        async interceptOutboundHttp(host, handler) { this.handler = handler; },
        getTcpPort(port) {
          return { fetch: async (request) => {
            if (port === 8787) {
              const { path, input } = await request.json();
              return this.handler.fetch("http://rhizo.internal" + path, {
                method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(input),
              });
            }
            if (request === "http://control/") return new Response(null, { status: 403 });
            return new Response(request.endsWith("/link") ? "x".repeat(43) : "ready");
          } };
        },
      };
      Object.defineProperty(ctx, "container", { value: container });
      super(ctx, env);
    }
  }
`;

async function boot(t, { legacy, offline, fail, beforeReply, google } = {}) {
  const { outputFiles } = await build({
    stdin: { contents: legacy ? entry.replace("super(ctx, { ...env, AI: { run } });",
      `super(ctx, { ...env, AI: { run } });
       if (!ctx.storage.kv.get("thread")) {
         ctx.storage.kv.put("turn:1:00", ${JSON.stringify(legacy)});
         ctx.storage.kv.put("thread", 2);
       }`) : google ? googleEntry : entry, resolveDir: join(import.meta.dirname, "../src") },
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
      ...(google ? { PI_GOOGLE_POLICY: JSON.stringify(google.policy), PI_GOOGLE_MODE: google.mode } : {}),
    },
    outboundService(request) {
      if (request.method === "GET" && request.url === issuer + "/cdn-cgi/access/certs")
        return Response.json({ keys: [jwk] });
      outbound.push(request.url);
      return new Response(null, { status: 403 });
    },
    serviceBindings: offline ? {} : {
      ...(google ? { PI_GOOGLE_WIF: google.binding } : {}),
      async AI(request) {
        const call = await request.json();
        calls.push(call);
        await beforeReply?.();
        if (fail) return Response.json({choices:[]});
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

async function proposed(thread = 1) {
  const { benchmark } = await import("../src/benchmark.ts");
  return { thread, id: randomUUID(), evidence: benchmark, hypothesis: "Synthetic hypothesis about C44",
    criterion: "Refute if error exceeds 2 GPa on a held-out test" };
}

test("legacy notes and human decisions coexist without AI or migration", async t => {
  const legacy = { id: randomUUID(), benchmark: true, text: "Earlier pinned snapshot", answer: "Prior advice",
    review: { note: "Earlier human note", savedAt: 10000 } };
  const { request, calls } = await boot(t, { legacy, offline: true });
  const data = await proposed(2);
  await request("/rhizo");
  await request("/rhizo/propose", data, 403, { token: null });
  await request("/rhizo/propose", { ...data, thread: 1 }, 409);
  const record = await request("/rhizo/propose", data);
  assert.equal(record.decision.author, "human");
  assert.equal(record.decision.observation, undefined);
  assert.equal(record.critique, undefined);
  const link = { thread: 2, decisionId: data.id };
  await request("/rhizo/critique", link, 503);
  await request("/rhizo/new", { thread: 2 });
  await request("/rhizo/append", { ...link, id: randomUUID(), kind: "proposed", text: "Check strain" });
  const archive = await request("/rhizo/notes", {});
  assert.deepEqual(archive.items.map(i => i.preview), [data.hypothesis, legacy.review.note]);
  assert.deepEqual((await request("/rhizo/status", { thread: 1 })).chat.entries, [legacy]);
  assert.equal((await request("/rhizo/status", { thread: 2 })).chat.decision.updates.length, 1);
  assert.deepEqual(calls, []);
});

test("human entries are immutable, scoped and independent of pending Pi critique", async t => {
  const started = Promise.withResolvers(), resume = Promise.withResolvers();
  const { request, calls, jwt } = await boot(t, { beforeReply: async () => {
    started.resolve();
    await resume.promise;
  } });
  const data = { ...await proposed(), author: "pi", savedAt: 1, updates: ["forged"],
    observation: { result: "PRIVATE result", source: "PRIVATE synthetic run" } };
  const link = { thread: 1, decisionId: data.id };
  const update = { ...link, id: randomUUID(), kind: "observed", text: "PRIVATE follow-up", source: "PRIVATE run 2" };
  for (const patch of [{ evidence: "changed" }, { hypothesis: "" }, { criterion: " " },
    { observation: { result: "no source" } }, { id: "bogus" }])
    await request("/rhizo/propose", { ...data, ...patch }, 400);
  for (const [path, body] of [["propose", data], ["append", update], ["critique", link]]) {
    await request("/rhizo/" + path, body, 403, { source: "https://other.example" });
    await request("/rhizo/" + path, body, 403, { token: null });
  }
  const saved = await request("/rhizo/propose", data);
  assert.equal(saved.decision.author, "human");
  assert.notEqual(saved.decision.savedAt, 1);
  assert.deepEqual(saved.decision.updates, []);
  assert.deepEqual(await request("/rhizo/propose", data), saved);
  await request("/rhizo/propose", { ...data, criterion: "overwrite" }, 409);
  await request("/rhizo/ask", { thread: 1, text: "wrong context", id: randomUUID() }, 409);
  const other = { token: jwt({ sub: "another" }) };
  await request("/rhizo/append", update, 409, other);
  await request("/rhizo/critique", link, 409, other);
  assert.deepEqual((await request("/rhizo/notes", {}, 200, other)).items, []);
  assert.equal((await request("/rhizo/status", {}, 200, other)).chat.decision, undefined);
  await request("/rhizo/append", { ...update, source: "" }, 400);
  await request("/rhizo/append", { ...update, kind: "proposed" }, 400);
  assert.deepEqual(calls, []);
  const pending = request("/rhizo/critique", link);
  try {
    await Promise.race([started.promise, delay(5000, null, { ref: false }).then(() => assert.fail("no dispatch"))]);
    const appended = await request("/rhizo/append", update);
    assert.equal(appended.decision.updates[0].author, "human");
    assert.deepEqual(await request("/rhizo/append", update), appended);
    await request("/rhizo/append", { ...update, text: "overwrite" }, 409);
  } finally { resume.resolve(); }
  const answered = await pending;
  assert.equal(answered.critique.author, "pi");
  assert.equal(answered.critique.answer, "reply 1");
  assert.equal(answered.decision.updates.length, 1);
  assert.deepEqual({ ...answered.decision, updates: [] }, saved.decision);
  assert.deepEqual(await request("/rhizo/critique", link), answered);
  assert.equal(calls.length, 1);
  const sent = calls[0].input.messages.at(-1).content;
  assert.ok(sent.includes(data.evidence) && sent.includes(data.hypothesis) && sent.includes(data.criterion));
  assert.ok(!JSON.stringify(calls).includes("PRIVATE"));
});

test("failed critique cannot replay or block a human follow-up", async t => {
  const { request, calls } = await boot(t, { fail: true });
  const data = await proposed();
  await request("/rhizo/propose", data);
  const link = { thread: 1, decisionId: data.id };
  await request("/rhizo/critique", link, 502);
  assert.equal((await request("/rhizo/critique", link)).critique.answer, undefined);
  const next = { ...link, id: randomUUID(), kind: "proposed", text: "Recheck the reference" };
  await request("/rhizo/append", next);
  const { chat } = await request("/rhizo/status", {});
  assert.equal(chat.decision.updates[0].text, next.text);
  assert.equal(chat.decision.evidence, data.evidence);
  assert.equal(calls.length, 1);
});

// Serve the actual Worker and CSP to Chrome. The fixture issues a synthetic
// Access assertion inside the test bridge, never to the browser or the network.
test("browser saves, critiques and reopens a decision after success or failure", async t => {
  const browser = await launch(t);
  for (const fail of [false, true]) {
    const { worker, jwt, calls } = await boot(t, { fail });
    const tab = await browser.newPage({ viewport: { width: fail ? 375 : 1280, height: 900 } });
    tab.setDefaultTimeout(10000);
    await tab.route("**/*", async route => {
      const req = route.request();
      if (new URL(req.url()).origin !== origin) return route.abort();
      const res = await worker.dispatchFetch(req.url(), {
        method: req.method(), body: req.postData(),
        headers: { ...req.headers(), "Cf-Access-Jwt-Assertion": jwt() },
      });
      await route.fulfill({ status: res.status, headers: Object.fromEntries(res.headers), body: await res.text() });
    });
    await tab.goto(origin + "/rhizo");
    await tab.click("summary");
    const snapshot = await tab.textContent("#snapshot");
    await tab.fill("#hypothesis", "Synthetic prediction <img>");
    await tab.click("#compare");
    await tab.getByText(/Save your hypothesis first/).waitFor();
    await tab.click("#propose");
    await tab.getByText(/Enter a hypothesis/).waitFor();
    await tab.fill("#criterion", "Refute above 2 GPa absolute error");
    await tab.check("#observed");
    await tab.fill("#result", "PRIVATE synthetic result");
    await tab.fill("#source", "PRIVATE fixture A");
    await tab.click("#propose");
    await tab.getByText(/Synthetic prediction/).waitFor();
    await tab.reload();
    await tab.getByText(/PRIVATE synthetic result/).waitFor();
    assert.equal(calls.length, 0);
    await tab.click("#critique");
    await tab.locator("#response").filter({hasText: fail ? "No confirmed critique" : "reply 1"}).waitFor();
    await tab.selectOption("#kind", "observed");
    await tab.fill("#detail", "PRIVATE synthetic follow-up");
    await tab.click("#append");
    await tab.getByText(/include a source/).waitFor();
    await tab.fill("#reference", "PRIVATE fixture B");
    await tab.click("#append");
    await tab.getByText(/PRIVATE synthetic follow-up/).waitFor();
    await tab.click("#new");
    await tab.getByText("Chat 2 of 2", {exact:true}).waitFor();
    await tab.reload();
    await tab.click("summary");
    await tab.fill("#hypothesis", "Second draft");
    await tab.fill("#criterion", "A different threshold");
    await tab.check("#observed");
    await tab.fill("#result", "Draft result");
    await tab.fill("#source", "Draft source");
    await tab.click("#browse");
    await tab.click("#items button");
    await tab.getByText("Chat 1 of 2", {exact:true}).waitFor();
    await tab.getByText(/PRIVATE fixture B/).waitFor();
    await tab.selectOption("#kind", "observed");
    await tab.fill("#detail", "Draft follow-up");
    await tab.fill("#reference", "Follow-up source");
    await tab.click("#latest");
    await tab.getByText("Chat 2 of 2", {exact:true}).waitFor();
    assert.equal(await tab.inputValue("#detail"), "");
    assert.equal(await tab.inputValue("#hypothesis"), "Second draft");
    assert.equal(await tab.inputValue("#criterion"), "A different threshold");
    assert.equal(await tab.isChecked("#observed"), true);
    assert.equal(await tab.inputValue("#result"), "Draft result");
    assert.equal(await tab.inputValue("#source"), "Draft source");
    await tab.click("#prev");
    await tab.getByText("Chat 1 of 2", {exact:true}).waitFor();
    assert.equal(await tab.inputValue("#hypothesis"), "");
    assert.equal(await tab.inputValue("#kind"), "observed");
    assert.equal(await tab.inputValue("#detail"), "Draft follow-up");
    assert.equal(await tab.inputValue("#reference"), "Follow-up source");
    await tab.selectOption("#kind", "proposed");
    await tab.fill("#detail", "Proposed replication");
    await tab.click("#append");
    await tab.locator("#timeline").getByText(/Proposed replication/).waitFor();
    if (!await tab.isVisible("#snapshot")) await tab.click("summary");
    assert.equal(await tab.textContent("#snapshot"), snapshot);
    assert.equal(await tab.locator("#snapshot a").count(), 2);
    assert.equal(await tab.locator("#timeline img").count(), 0);
    assert.equal(await tab.locator("#timeline article").count(), 4);
    assert.equal(await tab.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
    assert.equal(calls.length, 1);
    assert.ok(!JSON.stringify(calls).includes("PRIVATE"));
    await tab.close();
  }
});

test("Google requires Access plus a matching one-shot approval in the active Roam lease", async t => {
  const target = { provider: "google-vertex", model: "gemini-3.1-flash-lite" };
  const limits = { budgetMicros: 1_000_000, attempts: 3, concurrent: 1 };
  const policy = {
    ...target, ...limits, project: "example-project", location: "global", data: "public-text",
    revision: 1, expiresAt: Date.now() + 300_000, agents: [{ agent: "reviewer", ...limits }],
  };
  const path = "/google/v1/chat/completions";
  const text = "Compare the reference nickel elastic constants";
  const approvals = { action: "approve", ...target, agent: "reviewer", text };
  const { request: off } = await boot(t);
  assert.doesNotMatch(await off("/rhizo"), /id="google"/);
  await off("/rhizo/google", approvals, 404);

  const upstream = [];
  const google = { mode: "enabled", policy, async binding(req) {
    const data = await req.json();
    upstream.push(data);
    if (req.url.endsWith(":testIamPermissions")) return Response.json({ permissions: ["aiplatform.endpoints.predict"] });
    return Response.json({
      candidates: [{ finishReason: "STOP", content: { role: "model", parts: [{ text: "synthetic result" }] } }],
      usageMetadata: { promptTokenCount: 10, candidatesTokenCount: 2, totalTokenCount: 12 },
    });
  } };
  const { worker, jwt, request, calls } = await boot(t, { google });
  await request("/rhizo/google", { action: "probe" }, 403, { token: null });
  await request("/rhizo/google", approvals, 403, { source: "https://other.example" });
  await request("/rhizo/google", approvals, 403);
  await request("/rhizo/open", { recover: false });
  assert.deepEqual(upstream, []);
  const browser = await launch(t);
  const tab = await browser.newPage({ viewport: { width: 375, height: 820 } });
  tab.setDefaultTimeout(10000);
  await tab.route("**/*", async route => {
    const req = route.request();
    if (new URL(req.url()).origin !== origin) return route.abort();
    const res = await worker.dispatchFetch(req.url(), {
      method: req.method(), body: req.postData(),
      headers: { ...req.headers(), "Cf-Access-Jwt-Assertion": jwt() },
    });
    await route.fulfill({ status: res.status, headers: Object.fromEntries(res.headers), body: await res.text() });
  });
  await tab.goto(origin + "/rhizo");
  await tab.locator("#open:enabled").waitFor();
  await tab.click("#google summary");
  await tab.click("#google-ledger");
  await tab.getByText(/No packet attempts/).waitFor();
  await tab.click("#google-status");
  await tab.locator("#google-agent").waitFor();
  assert.equal(await tab.inputValue("#google-agent"), "reviewer");
  assert.equal(await tab.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
  await tab.click("#google-check");
  await tab.getByText(/Prediction permission confirmed/).waitFor();
  await tab.fill("#google-text", text);
  await tab.click("#google-approve");
  await tab.locator("#google-command").waitFor();
  const command = await tab.inputValue("#google-command");
  assert.equal(upstream.length, 1);
  const input = { model: target.model, stream: true, messages: [
    { role: "system", content: "PRIVATE" }, { role: "user", content: command },
  ] };
  await request("/fixture", { path: "/v1/chat/completions", input: {
    ...input, model: "@cf/deepseek-ai/deepseek-v4.1-flash-1214",
  } }, 403);
  await request("/fixture", { path, input: { ...input, model: "unknown" } }, 403);
  const stream = await request("/fixture", { path, input });
  assert.match(stream, /synthetic result/);
  assert.match(stream, /gemini-3.1-flash-lite/);
  assert.match(stream, /data: \[DONE\]/);
  assert.deepEqual(upstream[1].contents, [{ role: "user", parts: [{ text }] }]);
  await delay(1050);
  await request("/fixture", { path, input }, 403);
  tab.once("dialog", dialog => dialog.accept());
  await tab.click("#google-stop");
  await tab.getByText(/Google stopped for all agents/).waitFor();
  await request("/rhizo/google", approvals, 403);
  assert.equal(upstream.length, 2);
  assert.deepEqual(calls, []);
});
