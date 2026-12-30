import { modelConsoleHtml } from "./modelConsole";
import { generateText } from "ai";
import type { Env } from "../types";
import { piMode, piProfile, profileFingerprint } from "../../evals/piProfile";
import { getModelCatalog, configuredProvider } from "../agents/modelProfiles";
import { imageConfig } from "../agents/image";
import { providerRefusal } from "../agents/providerRefusal";
import { dailyRenderer, dailyVignetteStatus } from "../research/vignette";
import { evaluationCaptureEnabled } from "../telemetry/evaluationWindow";
import { selectModel } from "../agents/models";
import { getEvalSummary, getModelQualitySnapshot } from "../evals/store";
import { WORKSPACE_PRIVATE_HEADERS } from "../middleware/workspaceAccess";

const prefix = "internal:model-probe:v1:";
const json = (value: unknown, status = 200) => Response.json(value, { status, headers: WORKSPACE_PRIVATE_HEADERS });
const recordKey = (at: number) => prefix + String(9999999999999 - at).padStart(13, "0") + ":" + crypto.randomUUID();

interface Receipt {
  at: string;
  model: string;
  ok: boolean;
  latencyMs: number;
  reason: string;
}

async function recent(env: Env): Promise<Receipt[]> {
  const { keys } = await env.CONFIG.list({ prefix, limit: 12 });
  const rows = await Promise.all(keys.map(k => env.CONFIG.get<Receipt>(k.name, "json")));
  return rows.filter((r): r is Receipt => !!r);
}

async function snapshotForConsole(env: Env) {
  const catalog = getModelCatalog(env);
  const primary = catalog.interactiveDeep;
  const configured = configuredProvider(env, primary.provider);
  const [snapshot, summary, history, latest] = await Promise.all([
    getModelQualitySnapshot(env), getEvalSummary(env, 7), recent(env), dailyVignetteStatus(env),
  ]);
  return {
    utc: new Date().toISOString(), mode: piMode(env) ? "pi" : "direct",
    capture: evaluationCaptureEnabled(env),
    image: { ...imageConfig(env), dailyRenderer: dailyRenderer(env), latest },
    managed: configured && !!env.RHIZO_PI_ORIGIN,
    configured, primary: primary.modelId || null, judge: piProfile(env)?.judge ?? null,
    fingerprint: piMode(env) ? await profileFingerprint(env).catch(() => null) : null,
    profiles: catalog.profiles,
    quality: Object.entries(snapshot?.scores ?? {}).map(([model, score]) => ({ model, ...score })),
    provenance: snapshot?.provenance ?? "none", summary, history,
  };
}

export async function modelConsoleReadiness(env: Env) {
  try {
    const state = await snapshotForConsole(env);
    const html = modelConsoleHtml();
    return {
      ok: html.includes("Model operations") && html.includes("/workspace/model-ops") && state.profiles.length > 0,
      mode: state.mode, capture: state.capture,
      ...(state.managed ? { managed: true, fingerprint: state.fingerprint } : {}),
    };
  } catch {
    return { ok: false };
  }
}

export async function modelOps(env: Env, request: Request) {
  const url = new URL(request.url);
  if (url.pathname === "/workspace/model-ops" && request.method === "GET") {
    try {
      return json(await snapshotForConsole(env));
    } catch {
      return json({ error: "Model history unavailable" }, 503);
    }
  }
  const primary = getModelCatalog(env).interactiveDeep;
  const configured = configuredProvider(env, primary.provider);
  if (url.pathname !== "/workspace/model-ops/probe" || request.method !== "POST") {
    return json({ error: "Unknown operation" }, 404);
  }
  // Browser-only explicit action. Never forward an operator-supplied prompt,
  // model or endpoint. The surrounding workspace Access check runs first.
  if (request.headers.get("Origin") !== url.origin ||
      request.headers.get("Content-Type")?.split(";")[0].trim() !== "application/json") {
    return json({ error: "Same-origin JSON request required" }, 403);
  }
  if (!configured) return json({ error: "No primary model configured" }, 409);
  if (env.DEV_MODE === "true") return json({ error: "Probe disabled in development" }, 403);
  const started = Date.now();
  const receipt: Receipt = { at: new Date(started).toISOString(), model: primary.modelId,
    ok: false, latencyMs: 0, reason: "generation" };
  try {
    const result = await generateText({
      model: selectModel(env, "deep"), prompt: "Reply with OK only.",
      maxRetries: 0, maxOutputTokens: 128, abortSignal: AbortSignal.timeout(20_000),
    });
    receipt.ok = /^ok[.!]?$/i.test(result.text.trim());
    receipt.reason = receipt.ok ? "answered" : "unexpected_reply";
  } catch (error) {
    const detail = error as { statusCode?: number; name?: string };
    const status = detail?.statusCode;
    receipt.reason = providerRefusal(error) ?? (status === 429 ? "rate_limit"
      : status === 404 ? "model_unavailable" : /Abort|Timeout/.test(detail?.name ?? "") ? "timeout" : "generation");
  }
  receipt.latencyMs = Date.now() - started;
  try {
    await env.CONFIG.put(recordKey(started), JSON.stringify(receipt), { expirationTtl: 7 * 86400 });
  } catch {
    // The call already ran. Do not encourage anyone to repeat it to save a receipt.
    return json({ ...receipt, saved: false });
  }
  return json({ ...receipt, saved: true });
}
