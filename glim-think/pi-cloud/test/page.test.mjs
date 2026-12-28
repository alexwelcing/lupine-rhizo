// Like the model console test, the HTML here never uses live credentials or a network.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtemp, writeFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { test } from "node:test";
import { build } from "esbuild";

async function exercise() {
  const get = id => document.getElementById(id);
  const check = (condition, reason) => { if (!condition) throw Error(reason); };
  const tick = () => new Promise(resolve => setTimeout(resolve, 100));
  let calls = 0;
  const chat = { thread: 1, current: 1, entries: [] };
  window.fetch = async (path, req) => {
    check(req.method === "POST" && req.redirect === "error", "unsafe request");
    const { text, id } = JSON.parse(req.body);
    if (path === "/rhizo/status") return Response.json({ chat, roam: { interrupted: true, lastSave: 10000 } });
    if (path === "/rhizo/ask") {
      calls++;
      chat.entries.push({ text, id, answer: "<img src=x>" });
      return Response.json(chat);
    }
    if (path === "/rhizo/new") return Response.json({ thread: 2, current: 2, entries: [] });
    throw Error("unexpected request");
  };
  try {
    await tick();
    check(!get("send").disabled && get("save").disabled, "first load");
    check(get("open").textContent === "Restore last save", "missing recovery");
    get("message").value = "one question";
    get("send").click();
    get("send").click();
    await tick();
    check(calls === 1 && get("log").textContent.includes("one question"), "wrong request count");
    check(!get("log").querySelector("img") && get("log").textContent.includes("<img"), "unsafe rendering");
    check(document.documentElement.scrollWidth <= innerWidth, "overflow");
    get("new").click();
    await tick();
    check(get("prev").disabled === false && get("thread").textContent === "Chat 2 of 2", "new chat");
    document.body.dataset.outcome = "pass";
  } catch (error) { document.body.dataset.outcome = error.message; }
}

test("private console renders text, new threads and recovery on mobile and desktop", async t => {
  const { outputFiles } = await build({entryPoints: ["src/page.ts"], bundle: true, platform:"browser", format:"esm", write:false});
  const page = await import("data:text/javascript;base64," + Buffer.from(outputFiles[0].contents).toString("base64"));
  const response = page.consolePage();
  assert.match(response.headers.get("Content-Security-Policy"), /frame-ancestors 'none'/);
  const html = (await response.text()).replace("</script>", "(" + exercise.toString() + ")();</script>");
  const root = await mkdtemp(join(tmpdir(), "pi-page-"));
  t.after(() => rm(root, { recursive: true, force: true }));
  const file = join(root, "test.html");
  await writeFile(file, html);
  for (const width of [375, 1280]) {
    const run = spawnSync(process.env.CHROME_BIN || "google-chrome", [
      "--headless=new", "--no-sandbox", "--disable-dev-shm-usage", "--disable-extensions", "--disable-features=OptimizationGuideModelDownloading", "--no-first-run", "--timeout=3500", "--disable-gpu", "--disable-background-networking",
      "--user-data-dir=" + join(root, "profile-" + width), "--window-size=" + width + ",900",
      "--virtual-time-budget=2500", "--dump-dom", pathToFileURL(file).href,
    ], { encoding: "utf8", timeout: 30000, env: { HOME: root, PATH: process.env.PATH, LANG: "C.UTF-8" } });
    assert.equal(run.status, 0, run.stderr.slice(-250));
    assert.equal(run.stdout.match(/data-outcome="([^"]+)"/)?.[1], "pass", run.stdout.match(/<body[^>]*>/)?.[0] || run.stderr.slice(-250));
  }
});
