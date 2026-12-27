import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { generateAndStoreImage } from "../../agents/image";
import { generateAndStoreAudio } from "../../agents/tts";
import { buildStubEnv } from "../../testing/envStub";
import { createSqliteD1 } from "../../testing/sqliteD1";
import { dailyVignetteStatus, latestVignette, submitCustomVignette, submitDailyVignette } from "../vignette";

const request = vi.fn<(url: string, init: RequestInit) => Promise<Response>>();
const gif = "R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==";
const png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
const imageResponse = (b64_json: string) => Response.json({ data: [{ b64_json }] });
let ledger: ReturnType<typeof createSqliteD1>;
let env: ReturnType<typeof buildStubEnv>;

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date("2026-06-03T00:15:00Z"));
  vi.stubGlobal("fetch", request.mockReset());
  ledger = createSqliteD1();
  ledger.exec("CREATE TABLE claims (claim_id TEXT, claim_type TEXT, claim_data TEXT, created_at TEXT)");
  env = buildStubEnv({ DAILY_VIGNETTE_RENDERER: "gpt-image", LEDGER: ledger.db, OPENAI_API_KEY: "fixture", OPENAI_IMAGE_MODEL: "gpt-image-test" });
});
afterEach(() => {
  ledger.close();
  vi.useRealTimers();
  vi.unstubAllGlobals();
  // Ensure no fallback provider, legacy polling or user-supplied URL was contacted.
  for (const [url] of request.mock.calls) expect(new URL(url).origin).toBe("https://api.openai.com");
});

describe("daily research media", () => {
  it("selects measured named tests from yesterday UTC and stores one finished GIF per day", async () => {
    const insert = ledger.raw.prepare("INSERT INTO claims VALUES (?, 'AutoHypothesisEvaluation', ?, ?)");
    const measured = JSON.stringify({ verdict: "measured", test_name: "elastic_spread" });
    insert.run("prior", measured, "2026-06-01T23:59:00Z");
    insert.run("keep", measured, "2026-06-02T00:00:00Z");
    insert.run("today", measured, "2026-06-03T00:00:00Z");
    insert.run("broken", "{", "2026-06-02T02:00:00Z");
    insert.run("unscored", JSON.stringify({ verdict: "no_test" }), "2026-06-02T03:00:00Z");
    request.mockResolvedValueOnce(imageResponse(gif));
    const result = await submitDailyVignette(env);
    expect(result).toMatchObject({ ok: true, date_key: "2026-06-02", status: "complete" });
    vi.mocked(env.ARTIFACTS.head).mockResolvedValueOnce({ size: 100 } as R2Object);
    expect(await submitDailyVignette(env)).toMatchObject({ ok: true, vignette_id: result.vignette_id });
    expect(request).toHaveBeenCalledOnce();
    const [url, init] = request.mock.calls[0];
    expect(url).toBe("https://api.openai.com/v1/images/generations");
    expect(init).toMatchObject({ method: "POST", headers: { Authorization: "Bearer fixture" } });
    expect(JSON.parse(String(init.body))).toMatchObject({
      model: env.OPENAI_IMAGE_MODEL, output_format: "gif", frame_count: 15, frame_duration_ms: 400,
      prompt: expect.stringContaining("elastic_spread"),
    });
    expect(env.ARTIFACTS.put).toHaveBeenCalledWith(
      `vignettes/${result.vignette_id}.gif`, expect.any(Uint8Array),
      expect.objectContaining({ httpMetadata: expect.objectContaining({ contentType: "image/gif" }) }),
    );
    expect(await latestVignette(env)).toMatchObject({
      claim_ids: ["keep"], status: "complete", error: null, completed_at: expect.any(String),
      r2_url: expect.stringContaining(result.vignette_id + ".gif"),
    });
  });

  it("does not regenerate or report success for a historical record without its artifact key", async () => {
    await latestVignette(env);
    ledger.exec(`INSERT INTO daily_vignettes (vignette_id, date_key, prompt, status, created_at)
      VALUES ('old', '2026-06-02', '', 'complete', '2026-06-02')`);
    expect(await submitDailyVignette(env)).toMatchObject({ ok: false, status: "missing_artifact" });
    expect(await dailyVignetteStatus(env)).toMatchObject({ status: "missing_artifact" });
    expect(request).not.toHaveBeenCalled();
    expect(ledger.raw.prepare("SELECT status FROM daily_vignettes").all()).toEqual([{ status: "complete" }]);
  });

  it("retires old tasks, saves provider failures and retries under a fresh ID", async () => {
    expect(await latestVignette(env)).toBeNull();
    ledger.exec(`INSERT INTO daily_vignettes (vignette_id, date_key, task_id, prompt, status, created_at)
      VALUES ('old', '2026-06-02', 'retired', '', 'submitted', '2026-06-02')`);
    request.mockResolvedValueOnce(new Response("untrusted response", { status: 429 }));
    const failed = await submitDailyVignette(env);
    expect(failed).toMatchObject({ ok: false, status: "failed", error: "OpenAI image HTTP 429" });
    expect(await latestVignette(env)).toMatchObject({ status: "failed", r2_url: null, error: failed.error });
    expect(env.ARTIFACTS.put).not.toHaveBeenCalled();
    request.mockResolvedValueOnce(imageResponse(gif));
    const retry = await submitDailyVignette(env);
    expect(retry.ok).toBe(true);
    expect(retry.vignette_id).not.toBe(failed.vignette_id);
    expect(await latestVignette(env)).toMatchObject({ vignette_id: retry.vignette_id, status: "complete" });
    expect(await dailyVignetteStatus(env)).toMatchObject({ status: "complete", reason: null });
    expect(ledger.raw.prepare("SELECT * FROM daily_vignettes ORDER BY rowid").all()).toMatchObject([
      { status: "failed", task_id: "retired", poll_attempts: 0 },
      { status: "failed", error: "OpenAI image HTTP 429" },
      { status: "complete", error: null },
    ]);
    expect(request).toHaveBeenCalledTimes(2);
  });

  it.each([
    [429, "insufficient_quota", "billing"],
    [400, "billing_hard_limit_reached", "billing"],
    [403, "permission_denied", "access"],
    [429, "rate_limit_exceeded", "rate_limit_or_quota"],
  ] as const)("records %s %s without retries or raw response data", async (status, code, reason) => {
    request.mockResolvedValueOnce(Response.json({ error: { code, message: "private billing details" } }, { status }));
    expect(await submitDailyVignette(env)).toMatchObject({ ok: false, status: "failed" });
    expect(await dailyVignetteStatus(env)).toEqual({ date: "2026-06-02", status: "failed", reason });
    expect((await latestVignette(env))?.error).not.toContain("private");
    expect(request).toHaveBeenCalledOnce();
    expect(env.ARTIFACTS.put).not.toHaveBeenCalled();
  });

  it("does not persist thrown network errors in daily history", async () => {
    request.mockRejectedValueOnce(new Error("private request data"));
    expect(await submitDailyVignette(env)).toMatchObject({ ok: false, status: "failed" });
    expect((await latestVignette(env))?.error).toBe("OpenAI image request failed");
  });

  it("uses an edits request for an HTTPS first frame and rejects mislabeled PNG output", async () => {
    request.mockResolvedValueOnce(imageResponse(png));
    const reference = "https://example.org/crystal.png";
    const result = await submitCustomVignette(env, {
      round_label: "Elastic test", prompt: "Rotate the crystal", first_frame_image: reference,
    });
    expect(result).toMatchObject({ ok: false, status: "failed", error: "Invalid gif output" });
    expect(request.mock.calls[0][0]).toBe("https://api.openai.com/v1/images/edits");
    expect(JSON.parse(String(request.mock.calls[0][1].body))).toMatchObject({ images: [{ image_url: reference }] });
    expect(env.ARTIFACTS.put).not.toHaveBeenCalled();
  });

  it("stores a still image as PNG and surfaces storage failures", async () => {
    const opts = { prompt: "Cubic lattice", storageKey: "lattice.png" };
    request.mockResolvedValueOnce(imageResponse(png)).mockResolvedValueOnce(imageResponse(png));
    expect(await generateAndStoreImage(env, opts)).toMatchObject({ ok: true, r2_key: opts.storageKey });
    expect(JSON.parse(String(request.mock.calls[0][1].body))).toMatchObject({ output_format: "png" });
    vi.mocked(env.ARTIFACTS.put).mockRejectedValueOnce(new Error("private storage details"));
    expect(await generateAndStoreImage(env, opts)).toMatchObject({ ok: false, error: "storage unavailable" });
  });

  it("fails locally for missing keys and incompatible models", async () => {
    const opts = { text: "Elastic lattice", prompt: "Crystal", storageKey: "fixture" };
    const unconfigured = { ...env, OPENAI_API_KEY: undefined };
    for (const generate of [generateAndStoreImage, generateAndStoreAudio]) {
      expect(await generate(unconfigured, opts)).toMatchObject({ ok: false, error: "OPENAI_API_KEY unset" });
      expect(await generate(env, { ...opts, model: "retired" })).toMatchObject({ ok: false });
    }
    expect(request).not.toHaveBeenCalled();
    expect(env.ARTIFACTS.put).not.toHaveBeenCalled();
  });
});

describe("Realtime claim narration", () => {
  const opts = { text: "The measured elastic constants.", storageKey: "result.wav" };

  function mockSocket(events: object[]) {
    const target = new EventTarget();
    const socket = Object.assign(target, {
      accept: vi.fn(), close: vi.fn(),
      send: vi.fn((_json: string) => {
        for (const event of events) target.dispatchEvent(new MessageEvent("message", { data: JSON.stringify(event) }));
      }),
    });
    request.mockResolvedValueOnce({ webSocket: socket, status: 101 } as unknown as Response);
    return socket;
  }

  it("combines ordered audio chunks into a mono 24 kHz WAV with a disclosure", async () => {
    const socket = mockSocket([
      { type: "response.output_audio.delta", delta: btoa("\x01\x02") },
      { type: "response.output_audio.delta", delta: btoa("\x03\x04") },
      { type: "response.done", response: { status: "completed" } },
    ]);
    expect(await generateAndStoreAudio(env, opts)).toMatchObject({ ok: true, bytes: 48, r2_key: opts.storageKey });
    expect(request.mock.calls[0][0]).toMatch(/^https:\/\/api\.openai\.com\/v1\/realtime\?model=gpt-realtime/);
    expect(request.mock.calls[0][1].headers).toMatchObject({ Upgrade: "websocket", Authorization: "Bearer fixture" });
    expect(socket.accept).toHaveBeenCalledOnce();
    expect(socket.close).toHaveBeenCalledOnce();
    expect(JSON.parse(socket.send.mock.calls[0][0])).toMatchObject({
      type: "response.create", response: { input: [{ content: [{ type: "input_text", text: opts.text }] }] },
    });
    const [, body, metadata] = vi.mocked(env.ARTIFACTS.put).mock.calls[0];
    const bytes = body as Uint8Array;
    const view = new DataView(bytes.buffer);
    expect(new TextDecoder().decode(bytes.slice(0, 4))).toBe("RIFF");
    expect(view.getUint16(22, true)).toBe(1);
    expect(view.getUint32(24, true)).toBe(24000);
    expect(view.getUint32(40, true)).toBe(4);
    expect(Array.from(bytes.slice(44))).toEqual([1, 2, 3, 4]);
    expect(metadata).toMatchObject({
      httpMetadata: { contentType: "audio/wav" }, customMetadata: { disclosure: "AI-generated narration" },
    });
  });

  it.each(["failed", "cancelled"])("closes the socket without publishing %s audio", async status => {
    const socket = mockSocket([
      { type: "response.output_audio.delta", delta: btoa("\x01\x02") },
      { type: "response.done", response: { status } },
    ]);
    expect(await generateAndStoreAudio(env, opts)).toMatchObject({ ok: false, error: "Incomplete narration" });
    expect(socket.close).toHaveBeenCalledOnce();
    expect(env.ARTIFACTS.put).not.toHaveBeenCalled();
  });
});
