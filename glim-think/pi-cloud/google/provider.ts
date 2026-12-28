import { z } from "zod";
import { isPublicText } from "../../src/workspace/researchActivityContracts";
import { benchmark } from "../src/benchmark";
import { readBounded } from "../../src/middleware/boundedBody";

export const provider = "google-vertex";
export const model = "gemini-3.1-flash-lite";
export const endpoint = "http://rhizo.internal/google/v1/chat/completions";
export const meterName = "google:meter:v1";
export const selection = { provider: z.literal(provider), model: z.literal(model) };
export const alias = z.string().regex(/^[a-z][a-z0-9-]{0,31}$/);
export const prompt = z.string().trim().min(1).max(4096).refine(value =>
  value === benchmark || value.split("\n").every(line => isPublicText(line.trim())));

// Global Standard text pricing in micro-USD. Hold the entire published
// context and output limits, even though we only request a small fraction.
const maxInput = 1_048_576;
const maxOutput = 65_536;
const price = (input: number, output: number) => Math.ceil((input + 6 * output) / 4);
export const hold = price(maxInput, maxOutput);

export interface GoogleSettings {
  PI_GOOGLE_MODE?: string;
  PI_GOOGLE_POLICY?: string;
  PI_GOOGLE_WIF?: GcpCredentialBinding;
}

const limits = {
  concurrent: z.int().min(1).max(8),
  budgetMicros: z.int().nonnegative(),
  attempts: z.int().min(0).max(1000),
};
const policy = z.strictObject({
  ...selection, ...limits, revision: z.int().positive(),
  project: z.string().regex(/^[a-z][a-z0-9-]{4,28}[a-z0-9]$/),
  location: z.literal("global"), data: z.literal("public-text"),
  expiresAt: z.int().positive(),
  agents: z.array(z.strictObject({ agent: alias, ...limits })).min(1).max(32),
}).refine(p => new Set(p.agents.map(a => a.agent)).size === p.agents.length);
export type Policy = z.infer<typeof policy>;

export function configured(env: GoogleSettings) {
  const mode = env.PI_GOOGLE_MODE;
  if ((mode !== "check" && mode !== "enabled") || !env.PI_GOOGLE_POLICY ||
      typeof env.PI_GOOGLE_WIF?.fetch !== "function") return;
  try {
    const parsed = policy.safeParse(JSON.parse(env.PI_GOOGLE_POLICY));
    if (parsed.success && parsed.data.expiresAt > Date.now()) {
      return { mode, policy: parsed.data, wif: env.PI_GOOGLE_WIF };
    }
  } catch { /* An invalid private deployment setting is off. */ }
}
export type Route = NonNullable<ReturnType<typeof configured>>;

// The binding alone exchanges OIDC for short-lived OAuth and refreshes it.
// Never pass through headers, URLs, credentials or options from either app.
async function post(wif: GcpCredentialBinding, url: string, data: unknown, signal: AbortSignal) {
  const response = await wif.fetch(url, {
    method: "POST", headers: { "Content-Type": "application/json" },
    body: JSON.stringify(data), redirect: "manual", signal,
  });
  if (response.status !== 200 || response.headers.get("content-type")?.split(";")[0] !== "application/json") {
    await response.body?.cancel();
    const status = [401, 403, 429].includes(response.status) ? response.status : 502;
    return { status, data: undefined };
  }
  const body = new Request("https://response.invalid", {
    method: "POST", body: response.body, headers: response.headers,
  });
  return { status: 200, data: JSON.parse(await readBounded(body, 131072)) as unknown };
}

// Checks the project permission only. No model, prompt, token inspection,
// grant, pricing or billing lookup. Never treat this as authorization.
export async function probe({ policy, wif }: Route) {
  const permission = "aiplatform.endpoints.predict";
  const url = "https://cloudresourcemanager.googleapis.com/v1/projects/" + policy.project + ":testIamPermissions";
  const { status, data } = await post(wif, url, { permissions: [permission] }, AbortSignal.timeout(10_000));
  if (status !== 200) return status;
  return z.object({ permissions: z.tuple([z.literal(permission)]) }).safeParse(data).success ? 200 : 403;
}

const count = z.int().nonnegative();
const result = z.object({
  candidates: z.tuple([z.object({
    finishReason: z.literal("STOP"),
    content: z.object({
      role: z.literal("model"),
      parts: z.array(z.strictObject({ text: z.string(), thoughtSignature: z.string().optional() })).min(1),
    }),
  })]),
  usageMetadata: z.object({
    promptTokenCount: count.positive().max(maxInput),
    candidatesTokenCount: count.positive().max(maxOutput),
    thoughtsTokenCount: count.max(maxOutput).optional(),
    totalTokenCount: count,
  }),
});

export async function generate(route: Route, value: string, signal: AbortSignal) {
  if (route.mode !== "enabled" || route.policy.expiresAt <= Date.now() || signal.aborted)
    return { status: 403 };
  const url = "https://aiplatform.googleapis.com/v1/projects/" + route.policy.project +
    "/locations/global/publishers/google/models/" + model + ":generateContent";
  const { status, data } = await post(route.wif, url, {
    contents: [{ role: "user", parts: [{ text: prompt.parse(value) }] }],
    generationConfig: { candidateCount: 1, maxOutputTokens: 1024, responseModalities: ["TEXT"] },
  }, signal);
  if (status !== 200) return { status };
  const parsed = result.safeParse(data);
  if (!parsed.success) return { status: 502 };
  const { candidates, usageMetadata: usage } = parsed.data;
  const content = candidates[0].content.parts.map(p => p.text).join("").trim();
  const input = usage.promptTokenCount;
  const output = usage.candidatesTokenCount + (usage.thoughtsTokenCount ?? 0);
  if (output > maxOutput || usage.totalTokenCount !== input + output || !content || content.length > 32768)
    return { status: 502 };
  return { status: 200, content, input, output, micros: price(input, output) };
}
