import { boundChat } from "../../src/agents/piBinding";
import { verifiedPiOperator } from "../../src/middleware/access";
import type { Env } from "../../src/types";
import { MANAGED_PRIMARY as PRIMARY } from "../../evals/evidence";
import { readBounded } from "../../src/middleware/boundedBody";
import type { GoogleSettings } from "../google/provider";
export { PRIMARY, readBounded };

export interface Settings extends GoogleSettings, Pick<Env, "AI" | "CF_ACCESS_TEAM_DOMAIN" | "CF_ACCESS_AUD" | "ADMIN_EMAIL"> {
  PI_CLOUD_ORIGIN?: string;
  AGENT_NOTEBOOK?: string;
  AGENDA_EVIDENCE?: Fetcher;
  AGENDA_EVIDENCE_GRANT?: string;
  PI: DurableObjectNamespace<import("./worker").PiChat>;
  ROAM: DurableObjectNamespace<import("./roam").RoamBox>;
}

export const privateHeaders = {
  "Cache-Control": "private, no-store", "Referrer-Policy": "no-referrer",
  "X-Content-Type-Options": "nosniff", "X-Frame-Options": "DENY",
};
export const json = (payload: unknown, status = 200) => Response.json(payload, { status, headers: privateHeaders });
export const deny = (status = 403) => json({ error: "Request declined" }, status);

// Reuse the existing console's verifier. Bind state to the signed subject as
// well as the issuer and audience. A change of operator gets fresh objects.
export async function identity(request: Request, env: Settings) {
  const url = new URL(request.url);
  if (url.protocol !== "https:" || url.origin !== env.PI_CLOUD_ORIGIN ||
      request.headers.has("Cf-Access-Client-Id") ||
      !await verifiedPiOperator(request, env)) return;
  const part = request.headers.get("Cf-Access-Jwt-Assertion")!.split(".")[1];
  const { sub, iss, exp, type, common_name, nbf } = JSON.parse(atob(part.replace(/-/g, "+").replace(/_/g, "/")));
  if (!sub || typeof sub !== "string" || common_name || type !== "app" || nbf > Date.now() / 1000 ||
      !Number.isSafeInteger(exp) || exp * 1000 <= Date.now()) return;
  const hash = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(JSON.stringify([iss, env.CF_ACCESS_AUD, sub])));
  return { name: Array.from(new Uint8Array(hash), b => b.toString(16).padStart(2, "0")).join(""), expires: exp * 1000 };
}

// One rolling allowance per client, independent of resets and container starts.
// SQLite KV writes go through the object's output gate before model dispatch.
export function reserve(storage: DurableObjectStorage, now = Date.now()) {
  const recent = (storage.kv.get<number[]>("starts") ?? []).filter(t => t > now - 3600000);
  if (recent.length >= 24 || (recent.length && now - recent[recent.length - 1] < 1000)) return false;
  storage.kv.put("starts", [...recent, now]);
  return true;
}

// Text-only gateway. Neither the browser nor Roam can supply execution tools,
// endpoints or credentials. Return just validated text, even on a streamed request.
export async function completion(env: Settings, caller: "pi" | "roam", input: unknown) {
  const body = input as { model?: string, messages?: { role: string, content: unknown }[], stream?: boolean };
  if (body?.model !== PRIMARY || !Array.isArray(body.messages) ||
      body.messages.some(m => !["system", "developer", "user", "assistant"].includes(m?.role))) return deny(400);
  const messages = body.messages.map(({ role, content }) => ({ role, content }));
  if (new TextEncoder().encode(JSON.stringify(messages)).length > 131072) return deny(413);
  const result = await boundChat(env, { messages, model: PRIMARY, stream: false }, caller);
  if (!result.ok) return deny(result.status);
  const data = await result.json<{ choices: { message: { content: string, tool_calls?: unknown[] }, finish_reason: string }[] }>();
  const choice = data.choices[0];
  const content = choice.message?.content;
  if (choice.finish_reason !== "stop" || choice.message.tool_calls?.length || typeof content !== "string" ||
      !content.trim() || content.length > 32768) return deny(502);
  return textCompletion(PRIMARY, content, !!body.stream);
}

export function textCompletion(model: string, content: string, stream: boolean) {
  const base = { id: crypto.randomUUID(), model, created: Math.floor(Date.now() / 1000) };
  const message = { role: "assistant", content };
  if (!stream) return json({ ...base, object: "chat.completion", choices: [{ index: 0, message, finish_reason: "stop" }] });
  const chunk = (delta: object, finish_reason: string | null) => "data: " + JSON.stringify({
    ...base, object: "chat.completion.chunk", choices: [{ index: 0, delta, finish_reason }],
  }) + "\n\n";
  return new Response(chunk(message, null) + chunk({}, "stop") + "data: [DONE]\n\n", {
    headers: { ...privateHeaders, "Content-Type": "text/event-stream" },
  });
}
