import { pathToFileURL } from "node:url";

/** Use the same trusted-service credential as the Worker middleware.
 * Never follow a sign-in redirect with a service secret. */
export async function reportOps(service, env, request = fetch) {
  const { WORKER_URL, INTERNAL_TASK_TOKEN, CF_ACCESS_CLIENT_ID, CF_ACCESS_CLIENT_SECRET } = env;
  if (!INTERNAL_TASK_TOKEN?.trim()) throw new Error("INTERNAL_TASK_TOKEN is required");
  if (Boolean(CF_ACCESS_CLIENT_ID) !== Boolean(CF_ACCESS_CLIENT_SECRET)) {
    throw new Error("Incomplete Cloudflare Access service credentials");
  }
  const url = new URL("/ops/report", WORKER_URL);
  if (url.protocol !== "https:") throw new Error("WORKER_URL must use HTTPS");
  const headers = { "Content-Type": "application/json", "X-Internal-Token": INTERNAL_TASK_TOKEN };
  if (CF_ACCESS_CLIENT_ID) {
    headers["CF-Access-Client-Id"] = CF_ACCESS_CLIENT_ID;
    headers["CF-Access-Client-Secret"] = CF_ACCESS_CLIENT_SECRET;
  }
  const response = await request(url, {
    method: "POST", headers, redirect: "error", signal: AbortSignal.timeout(20_000),
    body: JSON.stringify({
      repo: env.GITHUB_REPOSITORY, workflow: env.GITHUB_WORKFLOW, run_id: env.GITHUB_RUN_ID,
      status: env.JOB_STATUS, commit_sha: env.GITHUB_SHA, branch: env.GITHUB_REF_NAME, service,
      run_url: `${env.GITHUB_SERVER_URL}/${env.GITHUB_REPOSITORY}/actions/runs/${env.GITHUB_RUN_ID}`,
      started_at: env.JOB_STARTED_AT || null,
    }),
  });
  if (!response.ok || (await response.json()).reported !== true) {
    throw new Error(`Worker did not acknowledge ${service} report (HTTP ${response.status})`);
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  await reportOps(process.argv[2], process.env);
}
