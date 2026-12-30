// Only the controlling DO can call this port. Never proxy it to a browser.
import { createServer } from "node:http";
import { mkdtemp, mkdir, writeFile, readFile } from "node:fs/promises";
import { execFile, spawn } from "node:child_process";
import { once } from "node:events";
import { promisify } from "node:util";
import { setTimeout as delay } from "node:timers/promises";
import { restore, save } from "./checkpoint.mjs";

process.umask(0o077);
const { CONTROL, PUBLIC_HOST, PRIMARY } = process.env;
const until = Number(process.env.UNTIL);
if (!Number.isSafeInteger(until) || until <= Date.now() || until > Date.now() + 1801000) throw Error("Invalid lease");
if (!CONTROL || !PUBLIC_HOST || !PRIMARY) throw Error("Incomplete configuration");
const home = await mkdtemp("/tmp/rhizo-");
const dir = home + "/data";
const cli = "/app/node_modules/.bin/pi-roam";
const options = { cwd: home, env: { PATH: "/usr/local/bin:/usr/bin:/bin", HOME: home, LANG: "C.UTF-8" } };
const run = async (...args) => (await promisify(execFile)(cli, [...args, "--dir", dir],
  { ...options, timeout: 10000, maxBuffer: 1024 * 1024 })).stdout;
const providers = JSON.parse(await readFile("/etc/pi/models.json", "utf8")).providers;
if (providers.rhizo.models[0].id !== PRIMARY) throw Error("Stale model profile");
let child, stopped, state = "new", busy = false;

async function start(bytes) {
  if (state !== "new") throw Error();
  state = "starting";
  await mkdir(dir, { mode: 0o700 });
  if (bytes.length) await restore(dir, bytes);
  await writeFile(dir + "/pi.json", JSON.stringify({ plugins: { updateChecks: false } }), { flag: "wx" });
  child = spawn(cli, ["server", "--dir", dir, "--host", "0.0.0.0", "--port", "8787", "--public-host", PUBLIC_HOST],
    { ...options, stdio: "ignore" });
  stopped = once(child, "close");
  for (let i = 0; i < 50 && child.exitCode === null && child.signalCode === null; i++) {
    await delay(250);
    let response;
    try { response = await fetch("http://127.0.0.1:8787/", { redirect: "manual", signal: AbortSignal.timeout(1500) }); }
    catch { continue; }
    await response.body?.cancel();
    if (response.status >= 400) continue;
    await run("config", "check", "--json");
    state = "running";
    return "ready";
  }
  throw Error();
}

async function checkpoint() {
  if (state === "running") {
    state = "closing";
    if (!child.kill("SIGTERM")) throw Error();
    const [code] = await stopped;
    if (code !== 0) throw Error();
    state = "stopped";
  }
  if (state !== "stopped") throw Error();
  return save(dir);
}
async function link() {
  if (state !== "running" || child.exitCode !== null || child.signalCode !== null) throw Error();
  const output = await run("login", "--link");
  const fragment = output.match(/\/_pi-roam\/sign-in\/owner\/#([a-zA-Z0-9_-]{43})(?![a-zA-Z0-9_-])/);
  if (!fragment) throw Error();
  return fragment[1];
}

// Independently close browser sockets if the object's alarm is delayed.
// Retain only the control port briefly so the alarm can still save the stores.
let closing;
function closeServer() {
  return closing ??= checkpoint();
}
setTimeout(() => { if (state === "running") void closeServer().catch(() => {}); }, until - Date.now());
setTimeout(() => process.exit(1), until + 180000 - Date.now());

createServer(async (req, res) => {
  res.setHeader("Cache-Control", "no-store");
  if (req.method !== "POST" || req.headers.authorization !== "Bearer " + CONTROL ||
      !["/start", "/save", "/link"].includes(req.url)) return res.writeHead(403).end();
  if (busy) return res.writeHead(409).end();
  busy = true;
  try {
    let size = 0;
    const chunks = [];
    for await (const chunk of req) {
      if ((size += chunk.length) > 16 * 1024 * 1024) throw Error();
      chunks.push(chunk);
    }
    const result = req.url === "/start" ? await start(Buffer.concat(chunks)) :
      req.url === "/save" ? await closeServer() : await link();
    res.end(result);
  } catch { res.writeHead(503).end(); }
  finally { busy = false; }
}).listen(8788, "0.0.0.0");
