import test from "node:test";
import assert from "node:assert/strict";
import { build } from "esbuild";
import { mkdtemp, writeFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { spawnSync } from "node:child_process";

// Self-contained fixture. No live host or credentials are available to the page.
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
    window.report.configured = false;
    el("refresh").click();
    await tick();
    check(el("probe").disabled, "unconfigured probe enabled");
    document.body.dataset.outcome = "pass";
  } catch (error) {
    document.body.dataset.outcome = error.message;
  }
}

test("real Chrome previews, cancels and sends one simulated check on mobile and desktop", async t => {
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
  const fixture = "window.report = " + JSON.stringify(report) + "; window.calls=0;" +
    "window.fetch = async (path, init) => { if (path.endsWith('/probe')) { window.calls++; " +
    "return Response.json({ok:true,model:window.report.primary,latencyMs:1,reason:'answered'}); } return Response.json(window.report); };";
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
