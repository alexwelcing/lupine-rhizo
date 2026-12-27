import { z } from "zod";
import { providerRefusal } from "./providerRefusal";
import type { Env } from "../types";
import { MANAGED_PRIMARY, MANAGED_JUDGE } from "../../evals/piProfile";
import { WORKSPACE_PRIVATE_HEADERS } from "../middleware/workspaceAccess";

export function modelSettings(id: string) {
  if (id === MANAGED_JUDGE || id === MANAGED_PRIMARY) return { chat_template_kwargs: { enable_thinking: false } };
  return {};
}

const name = z.string().regex(/^[\w.-]{1,128}$/);
const text = z.union([z.string(), z.array(z.object({ type: z.literal("text"), text: z.string() }))
  .transform(parts => parts.map(p => p.text).join(""))]);
const message = z.object({
  role: z.enum(["system", "developer", "user", "assistant", "tool"]),
  content: text.nullish(),
  tool_call_id: z.string().max(256).optional(),
  tool_calls: z.array(z.object({
    type: z.literal("function"), id: z.string().max(256),
    function: z.object({ name, arguments: z.string() }),
  })).max(32).optional(),
}).transform(m => ({ ...m, role: m.role === "developer" ? "system" : m.role, content: m.content ?? "" }));
const selector = z.object({ type: z.literal("function"), function: z.object({ name }) });
const completion = z.object({
  model: z.enum([MANAGED_PRIMARY, MANAGED_JUDGE]),
  messages: z.array(message).min(1).max(256),
  stream: z.boolean().default(false),
  max_tokens: z.number().int().positive().optional(),
  max_completion_tokens: z.number().int().positive().optional(),
  temperature: z.number().min(0).max(2).optional(),
  top_p: z.number().min(0).max(1).optional(),
  tools: z.array(z.object({ type: z.literal("function"), function: z.object({
    name, description: z.string().optional(), parameters: z.record(z.string(), z.unknown()).optional(),
  }) })).max(64).optional(),
  tool_choice: z.union([z.enum(["auto", "none", "required"]), selector]).optional(),
  n: z.literal(1).optional(), store: z.literal(false).optional(),
});

export type Caller = "pi" | "roam" | "eval" | "check" | "worker";
const failed = (status: number) => Response.json({ error: { message: "Completion unavailable" } },
  { status, headers: WORKSPACE_PRIVATE_HEADERS });

/** Accept only text and function declarations. No upstream URLs, arbitrary
 * passthrough options, attachments, batch requests or server tool execution. */
export async function boundChat(env: Pick<Env, "AI">, body: unknown, caller: Caller, signal?: AbortSignal) {
  const parsed = completion.safeParse(body);
  if (!parsed.success) return failed(400);
  const { model, messages, max_tokens, max_completion_tokens, stream, ...options } = parsed.data;
  if (caller === "eval" && (model !== MANAGED_JUDGE || options.tools)) return failed(403);
  const cap = caller === "check" ? 64 : caller === "eval" ? 256 : caller === "worker" ? 8192 : 4096;
  const inputs = {
    ...(caller === "check" ? {} : options),
    messages: caller === "check" ? [{ role: "user", content: "Reply with OK only." }] : messages,
    ...(stream ? { stream_options: { include_usage: true } } : {}),
    stream, store: false, max_tokens: Math.min(max_tokens ?? max_completion_tokens ?? cap, cap),
    ...modelSettings(model),
  };
  try {
    const deadline = AbortSignal.timeout(45_000);
    // The catalog includes only a subset of the allowed model IDs.
    const result: unknown = await env.AI.run(model as string, inputs, {
      signal: signal ? AbortSignal.any([signal, deadline]) : deadline,
    });
    if (stream && result instanceof ReadableStream) {
      return new Response(result, { headers: { ...WORKSPACE_PRIVATE_HEADERS, "Content-Type": "text/event-stream" } });
    }
    if (!stream && typeof result === "object" && result && "choices" in result &&
        Array.isArray(result.choices) && result.choices[0]?.message) {
      return Response.json({ ...result, model }, { headers: WORKSPACE_PRIVATE_HEADERS });
    }
    return failed(502);
  } catch (error) {
    // Preserve definitive pre-generation refusals for pending critiques.
    // Never copy provider messages or request data into responses.
    const cause = error as { statusCode?: number; httpStatus?: number; data?: unknown } | null;
    const statusCode = cause?.statusCode ?? cause?.httpStatus;
    const refusal = providerRefusal({ statusCode, data: cause?.data });
    // Preserve an explicit upstream throttle for the Worker drain. Client
    // session limits and ambiguous transport errors remain separate.
    if (caller === "worker" && !refusal && statusCode === 429) return failed(429);
    return failed(refusal === "access" ? 403 : refusal === "billing" ? 402 : 502);
  }
}
