import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { generateText, streamText } from "ai";
import { piResponse } from "../piSessions";
import { createSqliteD1 } from "../../testing/sqliteD1";
import { selectModel, selectDeepRoute } from "../../agents/models";
import { MANAGED_PRIMARY, MANAGED_JUDGE, managedModels, profileFingerprint } from "../../../evals/piProfile";
import { completedHour } from "../../../evals/evidence";
import type { Env } from "../../types";

const origin = "https://worker.example";
const headers = { "Content-Type": "application/json" };
const auth = { ADMIN_EMAIL: "operator@example.test", CF_ACCESS_TEAM_DOMAIN: "pi-test", CF_ACCESS_AUD: "pi" };
const sample = { model: MANAGED_PRIMARY, messages: [{ role: "user", content: "Test" }] };
const bearer = (client: string) => "rhz_" + client + "_" + "b".repeat(64);
const token = (client: string) => ({ Authorization: "Bearer " + bearer(client) });
async function sha(input: string) {
  const hash = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(input));
  return Array.from(new Uint8Array(hash), n => n.toString(16).padStart(2, "0")).join("");
}
const stream = () => {
  const chunk = (delta: object, finish_reason: string | null) => "data: " + JSON.stringify({
    object: "chat.completion.chunk", id: "fixture", created: 1, model: MANAGED_PRIMARY,
    choices: [{ index: 0, delta, finish_reason }],
  }) + "\n\n";
  return new Response(chunk({ role: "assistant", content: "OK" }, null) +
    chunk({}, "stop") + "data: [DONE]\n\n").body;
};
const run = vi.fn(async (model: string, options: Record<string, unknown>) => options.stream ? stream() : ({
  model, choices: [{ index: 0, message: { role: "assistant", content: "OK" }, finish_reason: "stop" }],
}));
let db: ReturnType<typeof createSqliteD1>;
let env: Env;
let jwt: string;
let jwk: JsonWebKey;
let fingerprint: string;
beforeAll(async () => {
  const pair = await crypto.subtle.generateKey({ name: "RSASSA-PKCS1-v1_5", modulusLength: 2048, publicExponent: new Uint8Array([1, 0, 1]), hash: "SHA-256" }, true, ["sign", "verify"]) as CryptoKeyPair;
  jwk = await crypto.subtle.exportKey("jwk", pair.publicKey) as JsonWebKey;
  const encode = (raw: string) => btoa(raw).replace(/=/g, "").replace(/\+/g, "-").replace(/\//g, "_");
  const data = encode(JSON.stringify({alg:"RS256", kid:"fixture"})) + "." + encode(JSON.stringify({
    email: auth.ADMIN_EMAIL, aud: auth.CF_ACCESS_AUD, iss: "https://pi-test.cloudflareaccess.com", exp: Date.now() / 1000 + 300,
  }));
  const signature = await crypto.subtle.sign("RSASSA-PKCS1-v1_5", pair.privateKey, new TextEncoder().encode(data));
  jwt = data + "." + encode(String.fromCharCode(...new Uint8Array(signature)));
  fingerprint = await profileFingerprint({ RHIZO_PI_MODELS: managedModels(origin) });
});
beforeEach(() => {
  db = createSqliteD1();
  db.exec("CREATE TABLE orchestrator_state(key TEXT PRIMARY KEY,value TEXT,updated_at TEXT)");
  env = { ...auth, RHIZO_PI_ORIGIN: origin, INTERNAL_TASK_TOKEN: "fixture", OPENAI_API_KEY: "old",
    LEDGER: db.db, AI: { run }, CONFIG: { get: async () => null, put: async () => {} } } as unknown as Env;
  vi.stubGlobal("fetch", vi.fn(async (input: string) => {
    expect(input).toBe("https://pi-test.cloudflareaccess.com/cdn-cgi/access/certs");
    return Response.json({ keys: [{ ...jwk, kid: "fixture" }] });
  }));
  run.mockClear();
});
afterEach(() => { db.close(); vi.unstubAllGlobals(); vi.useRealTimers(); });

async function route(path: string, extra: Record<string,string>, data?: unknown) {
  return (await piResponse(new Request(origin + path, { headers: { ...headers, ...extra },
    ...(data ? { method: "POST", body: JSON.stringify(data) } : {}) }), env))!;
}
const models = (client: string) => route("/pi/v1/models", token(client));
const complete = (client: string, data: object = sample) => route("/pi/v1/chat/completions", token(client), data);
const operator = (data: unknown, extra = {}) => route("/workspace/model-ops/session", { Origin: origin, "Cf-Access-Jwt-Assertion": jwt, ...extra }, data);
const approve = async (client: string) => ({ action: "approve", code: client + "-" + await sha(bearer(client)) });
const service = async (client: string, extra = {}) => route("/admin/pi/session", {
  "X-Rhizo-Profile": fingerprint, "X-Internal-Token": "fixture", ...extra,
}, { client, hash: await sha(bearer(client)), period: completedHour().sample_start });

describe("managed Pi", () => {
  it("uses the same binding and profile for actual non-streaming and streaming Worker generation", async () => {
    expect(await profileFingerprint(env)).toBe(fingerprint);
    const model = selectModel(env, "deep");
    expect((await generateText({ model, prompt: "Test", maxRetries: 0 })).text).toBe("OK");
    expect(await streamText({ model, prompt: "Test", maxRetries: 0 }).text).toBe("OK");
    expect(run.mock.calls.map(([id]) => id)).toEqual([MANAGED_PRIMARY, MANAGED_PRIMARY]);
    expect(fetch).not.toHaveBeenCalled();
    await expect(selectDeepRoute(env, { force: "openai" })).rejects.toThrow(/not configured/);
    for (const value of ["", "http://worker.example", origin + "/evil", "https://name@worker.example", origin + "?q"]) {
      await expect(selectDeepRoute({ ...env, RHIZO_PI_ORIGIN: value })).rejects.toThrow(/Pi profile/);
    }
    await expect(selectDeepRoute({ ...env, RHIZO_PI_API_KEY: "conflict" })).rejects.toThrow(/Pi profile/);
  });
  it("preserves only definitive binding denials through the AI SDK", async () => {
    for (const [failure, statusCode] of [
      [{ httpStatus: 401 }, 403], [{ statusCode: 402 }, 402],
      [{ statusCode: 429, data: { error: { code: "insufficient_quota" } } }, 402],
      [{ statusCode: 429 }, 429], [{ httpStatus: 429 }, 429],
      [{ message: "billing ambiguous" }, 502], [{ statusCode: 504 }, 502],
    ] as const) {
      run.mockRejectedValueOnce(failure);
      await expect(generateText({ model: selectModel(env, "deep"), prompt: "Test", maxRetries: 0 }))
        .rejects.toMatchObject({ statusCode });
    }
  });
  it("requires a signed, current operator identity, exact origin and explicit client", async () => {
    const pair = await approve("pi");
    expect((await models("pi")).status).toBe(401);
    for (const extra of [{ Origin: "https://untrusted.example" }, { "X-Internal-Token": "fixture" }, { "Cf-Access-Jwt-Assertion": "" }]) {
      expect((await operator(pair, extra)).status).toBe(403);
    }
    expect((await operator(await approve("eval"))).status).toBe(400);
    expect((await service("pi")).status).toBe(400);
    env.ADMIN_EMAIL = "other@example.test";
    expect((await operator(pair)).status).toBe(403);
    env.ADMIN_EMAIL = "";
    expect((await operator(pair)).status).toBe(403);
    env.ADMIN_EMAIL = auth.ADMIN_EMAIL;
    env.DEV_MODE = "true";
    expect((await operator(pair)).status).toBe(404);
    env.DEV_MODE = undefined;
    vi.useFakeTimers();
    vi.setSystemTime(Date.now() + 301000);
    expect((await operator(pair)).status).toBe(403);
    expect(db.businessWrites()).toEqual([]);
    expect(run).not.toHaveBeenCalled();
  });
  it("stores only the digest, bounds a concurrent burst, and revokes immediately", async () => {
    const pair = await approve("roam");
    expect((await operator(pair)).status).toBe(200);
    expect((await operator(pair)).status).toBe(409);
    expect((await models("pi")).status).toBe(401);
    const list = await models("roam");
    expect(list.headers.get("Cache-Control")).toContain("no-store");
    expect(await list.json()).toMatchObject({ data: [{id: MANAGED_PRIMARY},{id: MANAGED_JUDGE}] });
    const body = { ...sample, messages: [{role:"user", content:[{type:"text",text:"Hello"}]}], max_completion_tokens: 16384,
      tools: [{type:"function",function:{name:"read",parameters:{type:"object"}}}], stream: true, gateway: "ignore" };
    const calls = await Promise.all([complete("roam", body), complete("roam", body)]);
    expect(calls.map(r => r.status).sort()).toEqual([200, 429]);
    expect(run).toHaveBeenCalledOnce();
    const options = run.mock.calls[0][1];
    expect(options).toMatchObject({ max_tokens: 4096, stream_options:{ include_usage:true }, messages:[{role:"user", content:"Hello"}] });
    expect(options).not.toHaveProperty("gateway");
    expect(JSON.stringify(db.queries)).not.toContain(bearer("roam"));
    expect((await operator({action:"revoke",client:"roam"})).status).toBe(200);
    expect((await models("roam")).status).toBe(401);
    expect((await operator(pair)).status).toBe(409);
  });
  it("expires and caps requests even on failed models", async () => {
    expect((await operator(await approve("pi"))).status).toBe(200);
    vi.useFakeTimers();
    for (let i = 0; i < 24; i++) {
      vi.advanceTimersByTime(1100);
      run.mockRejectedValueOnce(new Error("sensitive"));
      const response = await complete("pi");
      expect(response.status).toBe(502);
      expect(await response.text()).not.toContain("sensitive");
    }
    expect((await complete("pi")).status).toBe(401);
    expect((await operator(await approve("roam"))).status).toBe(200);
    vi.advanceTimersByTime(3600_000);
    expect((await models("roam")).status).toBe(401);
  });
  it("restricts service grants, multimodal input and sample collection", async () => {
    expect((await service("check", {"X-Internal-Token":"wrong"})).status).toBe(403);
    expect((await service("check", {"X-Rhizo-Profile":"wrong"})).status).toBe(409);
    expect((await service("eval")).status).toBe(403);
    expect((await service("check")).status).toBe(200);
    expect((await complete("check", { ...sample, payload:"a".repeat(131072) })).status).toBe(413);
    expect((await complete("check")).status).toBe(200);
    expect(run.mock.calls[0][1]).toMatchObject({max_tokens:64,messages:[{role:"user",content:"Reply with OK only."}]});
    expect((await complete("check", { ...sample, model:MANAGED_JUDGE })).status).toBe(200);
    expect((await complete("check")).status).toBe(401);
    env.RHIZO_EVAL_CAPTURE = "1";
    expect((await service("eval")).status).toBe(200);
    expect((await service("eval")).status).toBe(409);
    expect((await complete("eval")).status).toBe(403);
    expect((await complete("eval", {...sample, model:"outside"})).status).toBe(400);
    expect((await complete("eval", {model:MANAGED_JUDGE,messages:[{role:"user",content:[{type:"image_url",image_url:"https://example.test"}]}]})).status).toBe(400);
    expect((await complete("eval", {...sample, model:MANAGED_JUDGE})).status).toBe(200);
    env.RHIZO_EVAL_CAPTURE = "0";
    expect((await complete("eval", {...sample, model:MANAGED_JUDGE})).status).toBe(403);
    expect(run).toHaveBeenCalledTimes(3);
  });
});
