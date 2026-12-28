import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { buildStubEnv, stubQueue } from "../../testing/envStub";
import { createSqliteD1 } from "../../testing/sqliteD1";
import { consumeBatch, enqueueTask } from "../../research/queue";
import { searchLiterature } from "../index";

const request = vi.fn<(url: string, init: RequestInit) => Promise<Response>>();
let ledger: ReturnType<typeof createSqliteD1>;
let env: ReturnType<typeof buildStubEnv>;
let body: unknown;
let now = Date.parse("2026-11-01T01:00:00Z");

beforeEach(async () => {
  ledger = createSqliteD1();
  now += 3_600_000;
  vi.spyOn(Date, "now").mockImplementation(() => now);
  vi.stubGlobal("fetch", request.mockReset());
  const queue = stubQueue();
  env = buildStubEnv({ LEDGER: ledger.db, RESEARCH_QUEUE: queue });
  await enqueueTask(env, { kind: "literature", query: "elastic constants", enqueued_at: new Date().toISOString(), dedup_key: "lit" });
  body = queue.sent[0];
});
afterEach(() => {
  ledger.close();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

async function deliver(attempts: number) {
  const message = { body, attempts, retry: vi.fn(), ack: vi.fn() };
  await consumeBatch({ messages: [message] } as unknown as Parameters<typeof consumeBatch>[0], env);
  const job = ledger.raw.prepare("SELECT outcome, attempts, error FROM research_jobs").get();
  return { ...message, job };
}

it("retries only eligible sources after a mixed 400, 429 and temporary failure", async () => {
  request.mockImplementation(async url => {
    if (url.includes("arxiv.org")) return new Response("", { status: 400, statusText: "private" });
    if (url.includes("openalex.org")) return new Response("", { status: 429, headers: { "Retry-After": "600" } });
    return new Response("", { status: 503, headers: { "Retry-After": "120" } });
  });
  const first = await deliver(1);
  expect(first.job).toMatchObject({ outcome: "pending", attempts: 1 });
  expect(first.job?.error).not.toContain("private");
  expect(first.retry).toHaveBeenCalledWith({ delaySeconds: 120 });
  expect(first.ack).not.toHaveBeenCalled();
  expect(request).toHaveBeenCalledTimes(3);
  // An early redelivery makes zero requests.
  now += 30_000;
  expect((await deliver(2)).retry).toHaveBeenCalledWith({ delaySeconds: 90 });
  expect(request).toHaveBeenCalledTimes(3);
  now += 90_000;
  expect((await deliver(3)).retry).toHaveBeenCalledWith({ delaySeconds: 480 });
  expect(request).toHaveBeenCalledTimes(4);
  expect(request.mock.calls[3][0]).toContain("semanticscholar.org");
  now += 480_000;
  request.mockImplementation(async url => Response.json(url.includes("openalex.org") ? { results: [] } : { data: [] }));
  const last = await deliver(4);
  expect(last.job).toMatchObject({ outcome: "success", attempts: 4, error: null });
  expect(last.ack).toHaveBeenCalledOnce();
  expect(request).toHaveBeenCalledTimes(6);
  expect(request.mock.calls.filter(([url]) => url.includes("arxiv.org"))).toHaveLength(1);
  for (const [url, options] of request.mock.calls) {
    expect(url).toMatch(/^https:/);
    expect(options.signal).toBeDefined();
  }
});

it("does not spend a retry on permanent rejections from every upstream", async () => {
  request.mockImplementation(async () => new Response("", { status: 403 }));
  const result = await deliver(1);
  expect(result.job).toMatchObject({ outcome: "failed", attempts: 1 });
  expect(result.ack).toHaveBeenCalledOnce();
  expect(result.retry).not.toHaveBeenCalled();
});

it("recognizes a short-lived cached empty search, but rejects malformed source replies", async () => {
  const options = { sources: ["openalex", "openalex"] as "openalex"[] };
  request.mockResolvedValueOnce(Response.json({ results: [] }));
  const query = "surface energies";
  const fresh = await searchLiterature(env, query, options);
  expect(fresh).toMatchObject({ results: { openalex: [] }, errors: {}, cached: { openalex: false } });
  expect(request).toHaveBeenCalledOnce();
  const saved = String(vi.mocked(env.ARTIFACTS.put).mock.calls[0][1]);
  now = Date.parse(JSON.parse(saved).cachedAt) + 30_000;
  vi.mocked(env.ARTIFACTS.get).mockResolvedValue({ text: async () => saved } as R2ObjectBody);
  expect((await searchLiterature(env, query, options)).cached.openalex).toBe(true);
  expect(request).toHaveBeenCalledOnce();
  now += 16 * 60_000;
  request.mockResolvedValueOnce(Response.json({ message: "private" }));
  const invalid = await searchLiterature(env, query, options);
  expect(invalid.errors.openalex).toBe("source unavailable");
  expect(env.ARTIFACTS.put).toHaveBeenCalledOnce();
});
