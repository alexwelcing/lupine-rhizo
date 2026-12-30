/**
 * Shared, non-executable subset of Pi / Pi Roam models.json.
 * Role order is fixed: primary text, then optional independent judge.
 * No command substitution, inline keys, custom headers or remote discovery.
 */
import { MANAGED_PRIMARY, retiredModel } from "./evidence.js";
export { MANAGED_PRIMARY };
export const MANAGED_JUDGE = "@cf/google/gemma-4-26b-a4b-it";

export function managedProfile(origin: string) {
  const url = new URL(origin);
  if (url.protocol !== "https:" || url.origin !== origin) throw new Error("Expected an HTTPS Worker origin");
  return { baseURL: origin + "/pi/v1", primary: MANAGED_PRIMARY, judge: MANAGED_JUDGE };
}

export function managedModels(origin: string) {
  const { baseURL, primary, judge } = managedProfile(origin);
  return JSON.stringify({ providers: { rhizo: {
    api: "openai-completions", apiKey: "$RHIZO_PI_API_KEY", baseUrl: baseURL,
    models: [{ id: primary }, { id: judge }],
  } } });
}

export interface PiSettings {
  RHIZO_PI_ORIGIN?: string;
  RHIZO_PI_MODELS?: string;
  RHIZO_PI_API_KEY?: string;
}

export function piMode(env: PiSettings): boolean {
  return env.RHIZO_PI_ORIGIN !== undefined || env.RHIZO_PI_MODELS !== undefined || env.RHIZO_PI_API_KEY !== undefined;
}

function exact(value: unknown, fields: string[]): value is Record<string, unknown> {
  return !!value && typeof value === "object" && !Array.isArray(value)
    && Object.keys(value).length === fields.length && fields.every(k => Object.hasOwn(value, k));
}

export function piProfile(env: PiSettings) {
  try {
    if (env.RHIZO_PI_ORIGIN !== undefined) {
      if (env.RHIZO_PI_MODELS !== undefined || env.RHIZO_PI_API_KEY !== undefined) return null;
      return managedProfile(env.RHIZO_PI_ORIGIN);
    }
    const doc: unknown = JSON.parse(env.RHIZO_PI_MODELS ?? "");
    if (!exact(doc, ["providers"]) || !exact(doc.providers, ["rhizo"])) return null;
    const p = doc.providers.rhizo;
    if (!exact(p, ["baseUrl", "api", "apiKey", "models"]) ||
        p.api !== "openai-completions" || p.apiKey !== "$RHIZO_PI_API_KEY" ||
        typeof p.baseUrl !== "string" || !Array.isArray(p.models) ||
        p.models.length < 1 || p.models.length > 2) return null;
    const url = new URL(p.baseUrl);
    if (url.protocol !== "https:" || url.username || url.password || url.search || url.hash ||
        url.origin + url.pathname !== p.baseUrl || !/^\/[a-zA-Z0-9._~/-]*$/.test(url.pathname)) return null;
    const ids: string[] = [];
    for (const model of p.models) {
      if (!exact(model, ["id"]) || typeof model.id !== "string" ||
          !/^[a-zA-Z0-9@][a-zA-Z0-9@_.:/-]{0,127}$/.test(model.id) ||
          retiredModel(model.id) || ids.includes(model.id)) return null;
      ids.push(model.id);
    }
    return { baseURL: p.baseUrl.replace(/\/$/, ""), primary: ids[0], judge: ids[1] ?? ids[0] };
  } catch {
    return null;
  }
}

export function requirePi(env: PiSettings) {
  const profile = piProfile(env);
  const apiKey = env.RHIZO_PI_API_KEY?.trim();
  if (!profile || !apiKey || /\s/.test(apiKey)) throw new Error("Pi profile or service credential unavailable");
  return { ...profile, apiKey };
}

// Compare deployments without sending the endpoint or either service credential.
// The fingerprint identifies configuration only. Authentication is separate.
export async function profileFingerprint(env: PiSettings) {
  const config = piProfile(env);
  if (!config) throw new Error("Pi configuration unavailable");
  const bytes = new TextEncoder().encode(JSON.stringify(config));
  const digest = await crypto.subtle.digest("SHA-256", bytes);
  return Array.from(new Uint8Array(digest), b => b.toString(16).padStart(2, "0")).join("");
}
