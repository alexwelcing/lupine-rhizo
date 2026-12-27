import test from "node:test";
import assert from "node:assert/strict";
import { reportOps } from "./report-ops.mjs";

const env = {
  WORKER_URL: "https://worker.example", INTERNAL_TASK_TOKEN: "internal",
  CF_ACCESS_CLIENT_ID: "id", CF_ACCESS_CLIENT_SECRET: "secret",
  JOB_STATUS: "failure", GITHUB_REF_NAME: 'topic/"quoted"', GITHUB_SHA: "abcdef",
};
test("posts an authenticated job result without putting credentials in the JSON", async () => {
  await reportOps("glim-think", env, async (url, init) => {
    assert.equal(url.href, "https://worker.example/ops/report");
    assert.equal(init.redirect, "error");
    assert.equal(init.headers["X-Internal-Token"], "internal");
    assert.equal(init.headers["CF-Access-Client-Secret"], "secret");
    const body = JSON.parse(init.body);
    assert.equal(body.status, "failure");
    assert.equal(body.commit_sha, env.GITHUB_SHA);
    assert.equal(body.branch, env.GITHUB_REF_NAME);
    assert.doesNotMatch(init.body, /internal|secret/);
    return Response.json({ reported: true });
  });
});
test("Access rejection, login pages, missing credentials and failed inserts fail reporting", async () => {
  for (const response of [new Response(null, { status: 403 }), new Response("sign in"), Response.json({ reported: false })]) {
    await assert.rejects(reportOps("glim-think", env, async () => response));
  }
  await assert.rejects(reportOps("glim-think", { ...env, INTERNAL_TASK_TOKEN: "" }), /INTERNAL_TASK_TOKEN/);
});
