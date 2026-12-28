import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { build } from "esbuild";
import { convertV4MiniflareOptions, Miniflare, Response } from "miniflare";

// Run the production harness inside workerd. The fake model is a local service
// binding so we can count dispatches even when the object aborts mid-turn.
const fixture = `
  import { turn } from "./harness.ts";
  export class Conversation {
    constructor(ctx, env) { this.ctx = ctx; this.env = env; }
    async fetch(request) {
      const { id, text } = await request.json();
      const complete = async body => {
        const response = await this.env.MODEL.fetch("https://fixture.invalid/" + id, {
          method: "POST", body: JSON.stringify(body),
        });
        if (id === "interrupt") this.ctx.abort("fixture interruption");
        return response;
      };
      try {
        return Response.json({ answer: await turn(this.ctx.storage, "fixture", id, text, complete) });
      } catch (error) {
        return Response.json({ error: error.message });
      }
    }
  }
  export default {
    async fetch(request, env) {
      try {
        return await env.PI.getByName(new URL(request.url).pathname).fetch(request);
      } catch (error) {
        return Response.json({ aborted: error.message });
      }
    }
  };
`;

test("Pi survives a full workerd restart and never repeats failed or interrupted inference", async t => {
  const { outputFiles } = await build({
    stdin: { contents: fixture, resolveDir: join(import.meta.dirname, "../src") },
    platform: "browser", conditions: ["workerd", "worker"], format: "esm", target: "esnext",
    bundle: true, write: false, external: ["node:*"],
  });
  const resourcePersistencePath = await mkdtemp(join(tmpdir(), "pi-sqlite-"));
  const calls = [];
  const outbound = [];
  const start = () => new Miniflare(convertV4MiniflareOptions({
    name: "harness-test", script: outputFiles[0].text, modules: true, cf: false,
    compatibilityDate: "2026-12-01",
    resourcePersistencePath, durableObjects: { PI: { className: "Conversation", useSQLite: true } },
    outboundService(request) {
      outbound.push(request.url);
      return new Response(null, { status: 403 });
    },
    serviceBindings: {
      async MODEL(request) {
        const body = await request.json();
        calls.push(body);
        if (new URL(request.url).pathname === "/error") return new Response(null, { status: 503 });
        const chunk = (delta, finish_reason) => "data: " + JSON.stringify({
          id: "test", model: body.model, created: 1, object: "chat.completion.chunk",
          choices: [{ index: 0, delta, finish_reason }],
        }) + "\n\n";
        const reply = { role: "assistant", content: "answer " + calls.length };
        return new Response(chunk(reply, null) + chunk({}, "stop") + "data: [DONE]\n\n",
          { headers: { "Content-Type": "text/event-stream" } });
      },
    },
  }));
  let worker = start();
  t.after(async () => {
    await worker.dispose();
    await rm(resourcePersistencePath, { recursive: true, force: true });
    assert.deepEqual(outbound, []);
  });
  async function ask(name, id, text) {
    const response = await worker.dispatchFetch("https://worker.invalid/" + name, {
      method: "POST", body: JSON.stringify({ id, text }),
    });
    return response.json();
  }
  assert.deepEqual(await ask("main", "one", "first"), { answer: "answer 1" });
  assert.deepEqual(await ask("failure", "error", "failed"), { error: "Pi turn failed" });
  assert.match((await ask("crash", "interrupt", "interrupted")).aborted, /fixture interruption/);
  assert.equal(calls.length, 3);

  await worker.dispose();
  worker = start();
  assert.deepEqual(await ask("main", "one", "first"), { answer: "answer 1" });
  assert.deepEqual(await ask("failure", "next", "new"), { error: "Incomplete Pi turn" });
  assert.deepEqual(await ask("crash", "next", "new"), { error: "Interrupted Pi turn" });
  assert.equal(calls.length, 3);
  assert.deepEqual(await ask("main", "two", "second"), { answer: "answer 4" });
  assert.equal(calls.length, 4);
  assert.deepEqual(calls[3].messages, [
    { role: "user", content: "first" },
    { role: "assistant", content: "answer 1" },
    { role: "user", content: "second" },
  ]);
  assert.ok(calls.every(body => body.model === "fixture" && body.stream && !body.tools));
});
