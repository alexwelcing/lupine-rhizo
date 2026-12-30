import { createHash, randomBytes } from "node:crypto";
import { completedHour } from "./evidence.js";
import { managedModels, profileFingerprint } from "./piProfile.js";

interface Runtime {
  WORKER_URL?: string;
  INTERNAL_TASK_TOKEN?: string;
  RHIZO_PI_MODELS?: string;
  RHIZO_PI_API_KEY?: string;
}

/** Only the trusted Worker receives the existing service credential.
 * Pi receives a per-run bearer with no authority over admin or workspace APIs. */
export async function openSession(env: Runtime, client: "check" | "eval") {
  const origin = env.WORKER_URL;
  const secret = env.INTERNAL_TASK_TOKEN?.trim();
  if (!origin || !secret || env.RHIZO_PI_MODELS !== undefined || env.RHIZO_PI_API_KEY !== undefined)
    throw new Error("Invalid managed Pi settings");
  const models = managedModels(origin);
  const fingerprint = await profileFingerprint({ RHIZO_PI_MODELS: models });
  const headers = { "X-Internal-Token": secret, "X-Rhizo-Profile": fingerprint, "Content-Type": "application/json" };
  const service = async (path: string, body?: string) => {
    const response = await fetch(origin + path, {
      headers, redirect: "error", method: body ? "POST" : "GET", body, signal: AbortSignal.timeout(20_000),
    });
    if (!response.ok || !response.headers.get("content-type")?.includes("application/json"))
      throw new Error("Worker service unavailable");
    const result = await response.json() as Record<string, unknown>;
    if (result.ok !== true || result.fingerprint !== fingerprint) throw new Error("Worker profile mismatch");
    return result;
  };
  const status = await service("/admin/model-console-health");
  if (status.mode !== "pi" || status.managed !== true || typeof status.capture !== "boolean")
    throw new Error("Managed Pi unavailable");
  if (client === "eval" && !status.capture) return "disabled";
  if (client === "check" && status.capture)
    throw new Error("Expected capture disabled");
  const key = "rhz_" + client + "_" + randomBytes(32).toString("hex");
  const hash = createHash("sha256").update(key).digest("hex");
  const period = client === "eval" ? completedHour().sample_start : null;
  const session = await service("/admin/pi/session", JSON.stringify({ client, hash, period }));
  if (session.client !== client || session.period !== period) throw new Error("Unexpected Pi grant");
  env.RHIZO_PI_MODELS = models;
  env.RHIZO_PI_API_KEY = key;
  return "ready";
}
