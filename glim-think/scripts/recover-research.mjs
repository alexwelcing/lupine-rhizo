import { setTimeout as delay } from "node:timers/promises";
import { pathToFileURL } from "node:url";
import { elements } from "./distill-coverage.mjs";

// No untrusted endpoint, SQL, prompt, or storage key inputs. Never log raw
// responses, request headers, job payloads, or historical provider errors.
export async function recover(operation, env = process.env, send = fetch, wait = delay) {
  const { WORKER_URL: origin, INTERNAL_TASK_TOKEN: token, GITHUB_SHA: revision } = env;
  if (!token || !revision || new URL(origin).origin !== origin || !origin.startsWith("https://")) throw Error("configuration");
  async function request(path, post = false) {
    const response = await send(origin + path, {
      method: post ? "POST" : "GET", redirect: "error", signal: AbortSignal.timeout(30_000),
      headers: post ? { "X-Internal-Token": token } : {},
    });
    if (!response.ok) throw Error("HTTP " + response.status);
    return response;
  }
  const health = await (await request("/health?revision=" + revision)).json();
  if (health.commit_sha !== revision) throw Error("revision mismatch");
  if (operation === "check-openai") {
    const result = await (await request("/ops/openai-selftest", true)).json();
    const reason = ["answered", "missing_or_invalid_key", "access", "billing", "rate_limit_or_quota",
      "timeout", "model_unavailable", "unexpected_reply", "request_failed"].includes(result.reason)
      ? result.reason : "unverified";
    const ok = result.ok === true && reason === "answered";
    const status = Number.isInteger(result.status) && result.status >= 400 && result.status < 600 ? result.status : undefined;
    console.log(JSON.stringify({ provider: "openai", ok, reason, status }));
    if (!ok) throw Error("OpenAI check failed");
    return;
  }
  if (operation === "recover-daily") {
    const job = await (await request("/admin/submit-vignette?recover=1", true)).json();
    if (!job.ok || !/^vignette-\d{4}-\d{2}-\d{2}-lattice-[\da-f-]{36}$/.test(job.vignette_id)) throw Error("daily run");
    const response = await request("/artifacts/vignettes/" + job.vignette_id + ".gif");
    const bytes = new Uint8Array(await response.arrayBuffer());
    if (response.headers.get("content-type") !== "image/gif" ||
      new TextDecoder().decode(bytes.slice(0, 6)) !== "GIF89a" || bytes.at(-1) !== 0x3b || bytes.length < 1000)
      throw Error("artifact verification");
    console.log(JSON.stringify({ verified_gif_bytes: bytes.length }));
    return;
  }
  const seed = operation === "recover-seed";
  if (!seed && operation !== "restore-coverage") throw Error("unknown operation");
  const targets = seed ? ["multiproperty_seed"] : elements;
  const kind = seed ? "multiproperty_seed" : "manifold_analysis";
  const pending = new Map();
  for (const task of targets) {
    const job = await (await request("/admin/recover-research?task=" + task, true)).json();
    if (!job.job_id || pending.has(job.job_id)) throw Error("reservation");
    pending.set(job.job_id, task);
  }
  // Dispatch receipts alone cannot establish successful completion.
  for (let i = 0; i < 36; i++) {
    await wait(5000);
    const { jobs } = await (await request("/research/jobs?limit=50&kind=" + kind)).json();
    for (const job of jobs) {
      if (!pending.has(job.job_id)) continue;
      if (job.outcome === "failed") throw Error("queued task failed");
      if (job.outcome === "success" && job.finished_at) pending.delete(job.job_id);
    }
    if (!pending.size) {
      console.log(JSON.stringify({ kind, completed: targets.length }));
      return;
    }
  }
  throw Error("queue timeout");
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  recover(process.argv[2]).catch(() => {
    console.error("Operation unverified. Check the deployed revision and bounded operation results.");
    process.exitCode = 1;
  });
}
