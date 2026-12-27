import test from "node:test";
import assert from "node:assert/strict";
import { build } from "esbuild";
import { mkdtemp, writeFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { spawnSync } from "node:child_process";

// Self-contained fixture. No live host or credentials are available to the page.
function installFixture() {
  window.calls = 0;
  window.sessions = [];
  window.fetch = async (path, init) => {
    if (path.endsWith("/probe")) {
      window.calls++;
      return Response.json({ ok:true, model:window.report.primary, latencyMs:1, reason:"answered" });
    }
    if (path === "/workspace/model-ops/session") {
      if (init.method !== "POST" || init.mode !== "same-origin" || init.cache !== "no-store" ||
          init.redirect !== "error" || init.headers["Content-Type"] !== "application/json") throw new Error();
      const body = JSON.parse(init.body);
      window.sessions.push(body);
      return Response.json({
        ok:window.success, client:body.client || body.code.split("-")[0],
        expiresAt:body.action === "approve" ? new Date(Date.now() + 3600000).toISOString() : null,
        detail:"private server error",
      }, {status:window.statusCode});
    }
    return Response.json(window.report);
  };
}

async function exercise() {
  const el = id => document.getElementById(id);
  const check = (ok, reason) => { if (!ok) throw new Error(reason); };
  const tick = () => new Promise(resolve => setTimeout(resolve, 100));
  try {
    await tick();
    check(!el("report").hidden, "no report");
    check(el("primary").textContent === window.report.primary, "wrong model");
    check(!el("history").querySelector("img"), "rendered markup");
    check(el("scores").querySelector(".meter"), "missing scores");
    document.querySelector("#profiles input:last-of-type").click();
    check(el("destination").textContent === "fast", "preview unavailable");
    el("probe").click();
    check(el("confirm").open, "missing confirmation");
    el("cancel").click();
    check(window.calls === 0, "preview made a call");
    el("probe").click();
    el("send").click();
    el("send").click();
    await tick();
    check(window.calls === 1 && el("outcome").textContent.includes("Passed"), "wrong call count or result");
    check(document.documentElement.scrollWidth <= innerWidth, "horizontal overflow " + innerWidth);
    check(el("pair").hidden, "unmanaged session controls");
    window.report.managed = true;
    el("refresh").click();
    await tick();
    check(!el("pair").hidden, "missing session controls");
    el("pair").open = true;
    el("pair-code").value = "invalid pairing input";
    el("review-pair").click();
    check(!el("pair-confirm").open && !el("pair-code").value, "invalid code accepted");
    const code = "roam-" + "5e".repeat(32);
    el("pair-code").value = code;
    el("review-pair").click();
    check(el("pair-confirm").open && el("pair-title").textContent === "Connect Pi Roam?", "approval confirmation");
    check(el("pair-terms").textContent.includes("24 billable") && !el("pair-code").value, "limits or input clearing");
    el("pair-cancel").click();
    el("pair-send").click();
    check(window.sessions.length === 0 && !el("pair-confirm").open, "cancel changed access");
    window.success = true;
    window.statusCode = 200;
    el("pair-code").value = code;
    el("review-pair").click();
    el("pair-send").click();
    el("pair-send").click();
    await tick();
    check(window.sessions.length === 1 && window.sessions[0].action === "approve" && window.sessions[0].code === code, "approval count or body");
    check(el("pair-result").textContent.includes("Pi Roam approved until") && !document.body.innerText.includes(code), "approval result");
    check(document.documentElement.scrollWidth <= innerWidth, "pairing overflow " + innerWidth);
    el("revoke-roam").click();
    check(el("pair-title").textContent === "Revoke Pi Roam?", "revocation confirmation");
    el("pair-send").click();
    await tick();
    check(window.sessions.length === 2 && window.sessions[1].action === "revoke" && window.sessions[1].client === "roam"
      && !window.sessions[1].code && el("pair-result").textContent === "Pi Roam access revoked.", "revocation");
    for (const status of [403, 200]) {
      window.statusCode = status;
      window.success = status !== 200;
      el("revoke-pi").click();
      el("pair-send").click();
      await tick();
      check(el("pair-result").textContent.includes("unconfirmed") && !el("pair-result").textContent.includes("private server error"),
        "untrusted status or server error");
    }
    check(window.calls === 1 && window.sessions.length === 4, "unexpected session traffic");
    window.report.configured = false;
    window.report.managed = false;
    el("refresh").click();
    await tick();
    check(el("probe").disabled, "unconfigured probe enabled");
    check(el("pair").hidden, "retained session controls after refresh");
    document.body.dataset.outcome = "pass";
  } catch (error) {
    document.body.dataset.outcome = error.message;
  }
}

test("Chrome checks a model, pairs and revokes a simulated Pi client on mobile and desktop", async t => {
  const dir = await mkdtemp(join(tmpdir(), "rhizo-console-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const bundle = await build({ entryPoints: ["src/workspace/modelConsole.ts"], format: "esm", write: false });
  const module = await import("data:text/javascript;base64," + Buffer.from(bundle.outputFiles[0].contents).toString("base64"));
  const model = "provider/a-long-model-id-to-exercise-the-mobile-layout";
  const row = { model: "<img src=x>", at: new Date().toISOString(), latencyMs: 1, reason: "access", ok: false };
  const report = { mode: "pi", configured: true, capture: true, utc: row.at, primary: model, judge: "judge",
    profiles: [{ id:"fast", label:"Fast", modelId:"fast", provider:"workers-ai", configured:true, role:"fast" },
      { id:"pi", label:"Shared primary", modelId:model, provider:"pi", configured:true, role:"deep" }],
    history: [row], provenance: "per_run", quality: [{model,score:0.8,n:9}], summary: [{label:"pass",count:7,avg_score:1}] };
  const fixture = "window.report = " + JSON.stringify(report) + "; (" + installFixture.toString() + ")();";
  const page = module.modelConsoleHtml().replace("<script>", "<script>" + fixture)
    .replace("</script>", "(" + exercise.toString() + ")();</script>");
  const path = join(dir, "test.html");
  await writeFile(path, page);
  for (const width of [375, 1280]) {
    const run = spawnSync(process.env.CHROME_BIN || "google-chrome", [
      "--headless=new", "--no-sandbox", "--disable-gpu", "--disable-background-networking",
      "--user-data-dir=" + join(dir, "profile-" + width), "--window-size=" + width + ",900",
      "--virtual-time-budget=2500", "--dump-dom", pathToFileURL(path).href,
    ], { encoding: "utf8", timeout: 30000 });
    assert.equal(run.status, 0, run.stderr.slice(-500));
    assert.equal(run.stdout.match(/data-outcome="([^"]+)"/)?.[1], "pass", "width " + width + ": " + run.stdout.match(/<body[^>]*>/)?.[0]);
  }
});
