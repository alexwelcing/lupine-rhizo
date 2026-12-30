import type { Env } from "../types";
import { providerRefusal } from "./providerRefusal";
import { providerKey } from "./providerKey";

function imageModel(env: Env, override?: string) {
  const id = override || env.OPENAI_IMAGE_MODEL?.trim() || "gpt-image-2.6-flare";
  return /^gpt-image-[\w.-]+$/.test(id) ? id : null;
}

/** Images always use a direct credential, even when Pi handles text. */
export function imageConfig(env: Env) {
  const model = imageModel(env);
  const keyConfigured = !!providerKey(env.OPENAI_API_KEY);
  return { model, keyConfigured, configured: keyConfigured && !!model };
}

/** One GPT Image request, including finished animated GIFs. Never send the
 * Worker key to a caller-supplied URL or fetch a remote result to mirror. */
export async function generateAndStoreImage(env: Env, opts: {
  prompt: string;
  storageKey: string;
  aspect_ratio?: string;
  prompt_optimizer?: boolean;
  animation?: { duration: number; firstFrame?: string };
  model?: string;
}): Promise<{ ok: boolean; r2_key?: string; r2_url?: string; model?: string; error?: string; latency_ms: number }> {
  const start = Date.now();
  const failure = (error: string) => ({ ok: false, error, latency_ms: Date.now() - start });
  const key = providerKey(env.OPENAI_API_KEY);
  if (!key) return failure("OPENAI_API_KEY unset");
  const model = imageModel(env, opts.model);
  if (!model) return failure("Expected a GPT Image model");
  const animation = opts.animation;
  const reference = animation?.firstFrame;
  if (reference && !/^https:\/\//.test(reference)) return failure("Expected HTTPS image reference");
  const [w, h] = (opts.aspect_ratio ?? "16:9").split(":").map(Number);
  const format = animation ? "gif" : "png";
  // These messages reach D1. Never persist provider bodies or thrown messages.
  let failureMessage = "OpenAI image request failed";
  try {
    const response = await fetch("https://api.openai.com/v1/images/" + (reference ? "edits" : "generations"), {
      method: "POST",
      headers: { Authorization: `Bearer ${key}`, "Content-Type": "application/json" },
      body: JSON.stringify({
        model, prompt: opts.prompt, n: 1, output_format: format,
        size: animation ? "auto" : w === h ? "1024x1024" : w > h ? "1536x1024" : "1024x1536",
        ...(reference ? { images: [{ image_url: reference }] } : {}),
        ...(animation ? { frame_count: 15, frame_duration_ms: Math.round(animation.duration * 100 / 15) * 10 } : {}),
      }),
      signal: AbortSignal.timeout(150_000),
    });
    if (!response.ok) {
      const statusCode = response.status;
      const data = statusCode === 400 || statusCode === 429 ? await response.json().catch(() => null) : null;
      const reason = providerRefusal({ statusCode, data });
      return failure(reason ? `OpenAI image ${reason}` : `OpenAI image HTTP ${statusCode}`);
    }
    failureMessage = `Invalid ${format} output`;
    const data = (await response.json() as { data?: { b64_json?: string }[] }).data?.[0]?.b64_json;
    if (!data) return failure("Missing OpenAI image output");
    const binary = atob(data);
    const bytes = new Uint8Array(binary.length);
    for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
    const signature = animation ? "GIF8" : "\x89PNG\r\n\x1a\n";
    if (bytes.length <= signature.length || !bytes.subarray(0, signature.length).every((b,i) => b === signature.charCodeAt(i))) {
      return failure(`Invalid ${format} output`);
    }
    failureMessage = "storage unavailable";
    await env.ARTIFACTS.put(opts.storageKey, bytes, {
      httpMetadata: { contentType: `image/${format}`, cacheControl: "public, max-age=31536000, immutable" },
      customMetadata: { model },
    });
    return { ok: true, model, r2_key: opts.storageKey, r2_url: `/artifacts/${opts.storageKey}`, latency_ms: Date.now() - start };
  } catch (error) {
    return failure(error instanceof Error && error.name === "TimeoutError" ? "Image timeout" : failureMessage);
  }
}
