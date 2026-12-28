// Runs only in the network-isolated Docker test. Supervisor and CLI output
// can contain a login URL, so print only test phases and fixed status labels.
import { execFile, spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { once } from "node:events";
import { cp, mkdir, readFile, readdir, writeFile } from "node:fs/promises";
import { createServer, get, request } from "node:http";
import { networkInterfaces } from "node:os";
import { setTimeout as wait } from "node:timers/promises";
import { promisify } from "node:util";

const PRIMARY = "@cf/deepseek-ai/deepseek-v4.1-flash-1214";
const google = process.argv[2] === "google";
const selected = google ? "gemini-3.1-flash-lite" : PRIMARY;
const PUBLIC_HOST = "roam.example";
const base = "http://127.0.0.1:8788";
let phase = "isolation", calls = 0, accepted = 0;
const check = condition => { if (!condition) throw Error(); };

const mock = createServer(async (request, response) => {
  calls++;
  try {
    check(calls <= 2 && request.method === "POST" && request.url === (google ? "/google" : "") + "/v1/chat/completions");
    check(request.headers.host === "rhizo.internal" && request.headers.authorization === "Bearer binding-only");
    let body = "";
    for await (const chunk of request) body += chunk;
    const job = JSON.parse(body);
    check(job.stream && job.model === selected && !job.tools?.length);
    if (google) {
      const content = job.messages.at(-1).content;
      const text = typeof content === "string" ? content : content.map(p => p.text).join("");
      check(text.includes("RHIZO-GOOGLE-V1 00000000-0000-4000-8000-000000000001\nReply RHIZOONLINE\nEND-RHIZO-GOOGLE"));
    }
    const expected = calls === 1 ? "RHIZOONLINE" : "RESUMED";
    check(job.messages.at(-1).role === "user" && JSON.stringify(job.messages.at(-1)).includes(expected));
    if (calls === 2) check(job.messages.some(m => m.role === "assistant" && JSON.stringify(m).includes("RHIZOONLINE")));
    const event = (delta, finish_reason) => "data: " + JSON.stringify({
      model: selected, object: "chat.completion.chunk", id: "fixture", created: 1,
      choices: [{ index: 0, delta, finish_reason }],
    }) + "\n\n";
    accepted++;
    response.writeHead(200, { "Content-Type": "text/event-stream" });
    response.write(event({ role: "assistant", content: expected }, null));
    response.end(event({}, "stop") + "data: [DONE]\n\n");
  } catch {
    response.writeHead(400).end();
  }
});

async function expectMarker(path, expected) {
  for (let i = 0; i < 100; i++) {
    const marker = await readFile(path, "utf8").catch(() => "");
    if (marker.trim() === expected) return;
    if (!["", "started", "sent"].includes(marker.trim())) throw Error();
    await wait(250);
  }
  throw Error();
}

// Load the test plugin using the supported CLI in the test container alone.
// After a cold start ask the restored worker to read its own previous answer.
async function plugin(home, session) {
  const dir = home + "/data";
  const path = dir + "/plugins/rhizo-check";
  await mkdir(path, { recursive: true, mode: 0o700 });
  await cp("/app/test-plugin/plugin.json", path + "/plugin.json");
  if (!session) {
    await cp("/app/test-plugin/server.ts", path + "/server.ts");
  } else {
    await writeFile(path + "/server.ts", `
      import { contribute, defineFacet, plugin } from "@earendil-works/pi-roam/v1";
      import { SessionControl } from "@earendil-works/pi-roam/v1/sessions";
      import { writeFileSync } from "node:fs";
      const check = plugin("rhizo.check");
      export default defineFacet(host => contribute(host, check.id("read"), self => {
        self.onLive(async ctx => {
          const channel = await ctx.get(SessionControl, { session: ${JSON.stringify(session)} });
          const { state, answers } = await channel.answer({ entries: 6 }, ctx);
          const ok = state === "idle" && answers.length === 1 && answers[0].text.trim() === "RHIZOONLINE"
            && answers[0].author?.kind === "plugin" && answers[0].author.plugin === check.name;
          let continued = false;
          if (ok) {
            await channel.send({text:"Reply only RESUMED", author:{kind:"plugin", plugin:check.name,name:"Rhizo connection check"}, requestId:"restored-turn"},ctx);
            for(let step = 0; step < 60; step++) {
              await new Promise(resolve => setTimeout(resolve, 250));
              const reply = await channel.answer({ entries: 8 }, ctx);
              if(reply.answers.at(-1)?.text.trim() === "RESUMED") { continued = true; break; }
            }
          }
          writeFileSync("/tmp/rhizo-restored", continued ? "restored" : "failed", { flag: "wx", mode: 0o600 });
        });
      }));
    `);
  }
  await promisify(execFile)("/app/node_modules/.bin/pi-roam", ["apply", "--dir", dir], {
    cwd: home, env: { HOME: home, PATH: process.env.PATH }, timeout: 30_000,
  });
  phase = session ? "reading restored response" : "receiving the first response";
  if (session) await expectMarker("/tmp/rhizo-restored", "restored");
  else await expectMarker("/tmp/rhizo-result", "Roam confirmed RHIZOONLINE");
}

async function boot(previous) {
  phase = "starting supervisor";
  const prior = await readdir("/tmp");
  const CONTROL = randomUUID();
  const supervisor = spawn(process.execPath, ["/app/supervisor.mjs"], {
    env: { CONTROL, PUBLIC_HOST, PRIMARY, UNTIL: String(Date.now()+180000), PATH: process.env.PATH }, stdio: "ignore",
  });
  const closed = once(supervisor, "close");
  async function post(route, body) {
    phase = (previous ? "restore " : "new ") + route;
    const response = await fetch(base + route, {
      method: "POST", headers: { Authorization: "Bearer " + CONTROL },
      body, redirect: "error", signal: AbortSignal.timeout(40_000),
    });
    check(response.ok && response.headers.get("Cache-Control") === "no-store");
    return response;
  }
  try {
    for (let i = 0; i < 80; i++) {
      const denial = await fetch(base + "/start", { method: "POST" }).catch(() => null);
      if (denial) {
        check(denial.status === 403);
        break;
      }
      check(i < 79 && supervisor.exitCode === null);
      await wait(100);
    }
    check(await (await post("/start", previous?.bytes)).text() === "ready");
    phase = "control authorization";
    for (const path of ["/save", "/link"]) {
      const denied = await fetch(base + path, { method: "POST", redirect: "error" });
      check(denied.status === 403);
    }
    const linkToken = await (await post("/link")).text();
    check(/^[A-Za-z0-9_-]{43}$/.test(linkToken));
    // Exercise the real supported sign-in flow only on this disposable synthetic server.
    phase = "owner page";
    const [page] = await once(get("http://127.0.0.1:8787/_pi-roam/sign-in/owner/", {
      headers: { Host: PUBLIC_HOST }, signal: AbortSignal.timeout(5000),
    }), "response");
    page.resume();
    check(page.statusCode === 200 && page.headers["content-type"]?.startsWith("text/html"));
    phase = "owner sign-in";
    const redeem = request("http://127.0.0.1:8787/_pi-roam/sign-in/owner/", {
      method: "POST", headers: { Host: PUBLIC_HOST, Origin: "https://" + PUBLIC_HOST, "Content-Type": "application/json" },
      signal: AbortSignal.timeout(5000),
    });
    const result = once(redeem, "response");
    redeem.end(JSON.stringify({ token: linkToken }));
    const [signedIn] = await result;
    let json = "";
    for await (const part of signedIn) json += part;
    check(signedIn.statusCode === 200 && JSON.parse(json).open === "/" && !!JSON.parse(json).token);
    if (process.argv[2] === "locked") {
      phase = "device policy";
      const policy = JSON.parse(await readFile("/etc/pi/pi.json", "utf8"));
      check(!policy.plugins.ownFolder && !policy.plugins.allowSources.length &&
        policy.kinds["pi.providers.model-provider"].make === "listed");
      const bytes = Buffer.from(await (await post("/save")).arrayBuffer());
      check(bytes.length > 4096 && calls === 0);
      return { bytes };
    }
    phase = "applying test plugin";
    const homes = (await readdir("/tmp")).filter(name => name.startsWith("rhizo-") && !prior.includes(name));
    check(homes.length === 1);
    await plugin("/tmp/" + homes[0], previous?.session);
    const bytes = Buffer.from(await (await post("/save")).arrayBuffer());
    phase = "verifying private checkpoint";
    const { files } = JSON.parse(bytes.toString("utf8", 0, bytes.indexOf(10)));
    check(files.length === 2 && files[0].path === "server/store.sqlite");
    const session = /^workers\/([0-9a-f-]{36})\/store\.sqlite$/.exec(files[1].path)?.[1];
    check(session && (!previous || previous.session === session));
    check(calls === (previous ? 2 : 1) && accepted === calls);
    return { session, bytes };
  } finally {
    supervisor.kill("SIGTERM");
    await closed;
  }
}

try {
  check(process.getuid() !== 0 && process.cwd() === "/app");
  check(Object.values(networkInterfaces()).flat().every(address => address.internal));
  process.umask(0o077);
  mock.listen(80, "127.0.0.1");
  await once(mock, "listening");
  const checkpoint = await boot();
  if (!google) await boot(checkpoint);
  if (google) console.log("Pi Roam selected the Google profile and sent one synthetic command over loopback.");
  else if (process.argv[2] === "locked") console.log("Locked image passed startup, owner page, save and restore.");
  else console.log("Pi Roam passed owner sign-in, streamed turn and cold restore checks with one local model call per turn.");
} catch {
  console.error("Roam container check failed during " + phase + " (requests " + calls + ", accepted " + accepted + ")");
  process.exitCode = 1;
} finally {
  mock.close();
}
