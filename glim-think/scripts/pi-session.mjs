// An interactive, disposable Pi or Pi Roam client for the owner's workstation.
import { spawn } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { once } from "node:events";
import { access, constants, mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { delimiter, isAbsolute, join } from "node:path";
import { createInterface } from "node:readline/promises";
import { pathToFileURL } from "node:url";

function workerOrigin(value) {
  const url = URL.canParse(value) ? new URL(value) : null;
  if (!url || url.protocol !== "https:" || ![url.origin, url.origin + "/"].includes(value)) {
    throw new Error("Expected an exact HTTPS Worker origin");
  }
  return url.origin;
}

async function modelList(origin, key, request) {
  const response = await request(origin + "/pi/v1/models", {
    headers: { Authorization: "Bearer " + key }, redirect: "error", signal: AbortSignal.timeout(10_000),
  });
  if (!response.ok || !response.headers.get("content-type")?.startsWith("application/json")) {
    throw new Error("Session unavailable");
  }
  const list = await response.json();
  const ids = Array.isArray(list?.data) ? list.data.map(item => item?.id) : [];
  if (list?.object !== "list" || ids.length !== 2 || ids[0] === ids[1] ||
      !ids.every(id => typeof id === "string" && /^[a-zA-Z0-9@][a-zA-Z0-9@_.:/-]{0,127}$/.test(id))) {
    throw new Error("Unexpected model list");
  }
  // No commands, endpoint, headers or other settings from the response.
  return ids.map(id => ({ id }));
}

async function run(binary, args, options) {
  const child = spawn(binary, args, options);
  const terminate = () => child.kill("SIGTERM");
  const interrupt = () => {}; // Ctrl-C goes directly to the foreground client too.
  process.on("SIGINT", interrupt);
  process.on("SIGTERM", terminate);
  process.on("SIGHUP", terminate);
  try {
    const [status] = await once(child, "close");
    if (status !== 0) throw new Error("Client stopped");
  } finally {
    process.off("SIGINT", interrupt);
    process.off("SIGTERM", terminate);
    process.off("SIGHUP", terminate);
  }
}

export async function session(client, target, approve, { request = fetch, launch = run } = {}) {
  if (!["pi", "roam"].includes(client)) throw new Error("Unknown client");
  const origin = workerOrigin(target);
  const key = "rhz_" + client + "_" + randomBytes(32).toString("hex");
  const code = client + "-" + createHash("sha256").update(key).digest("hex");
  await approve(origin + "/workspace/model-console", code);
  const models = await modelList(origin, key, request);
  const home = await mkdtemp(join(tmpdir(), "rhizo-pi-"));
  try {
    const roam = client === "roam";
    const directory = join(home, client);
    await mkdir(directory, { mode: 0o700 });
    // Roam 1.12 resolves $NAME using a fresh login shell, ignoring inherited
    // variables. Its private local adapter reads only this process variable.
    // No arguments or command text here come from the operator or the server.
    const apiKey = roam ? "!/usr/bin/printenv RHIZO_PI_API_KEY" : "$RHIZO_PI_API_KEY";
    const rhizo = { api: "openai-completions", baseUrl: origin + "/pi/v1", apiKey, models };
    await writeFile(join(directory, "models.json"), JSON.stringify({ providers: { rhizo } }),
      { mode: 0o600, flag: "wx" });
    const env = {
      HOME: home, PATH: (process.env.PATH ?? "").split(delimiter).filter(isAbsolute).join(delimiter),
      TERM: process.env.TERM, LANG: process.env.LANG, RHIZO_PI_API_KEY: key,
      ...(roam ? {} : { PI_CODING_AGENT_DIR: directory }),
    };
    const options = { cwd: directory, env, stdio: "inherit", shell: false };
    if (roam) {
      // A fresh Roam normally gives its agent coding tools on this device.
      // Keep local execution, machine access and sharing plugins out of this
      // disposable client. A managed workstation's OS policy still applies.
      const off = [
        "pi.tools", "pi.terminals", "pi.mcp", "pi.ports", "pi.ssh", "pi.radius",
        "pi.git", "pi.vcs", "pi.prompt", "pi.subagents", "pi.agent-to-agent",
        "pi.public-address", "pi.html-widgets", "pi.model-tools",
      ];
      await writeFile(join(directory, "pi.json"), JSON.stringify({ plugins: { off, updateChecks: false } }),
        { mode: 0o600, flag: "wx" });
      await launch("pi-roam", ["server", "--dir", directory, "--host", "127.0.0.1", "--port", "0"], options);
    } else {
      await launch("pi", ["--provider", "rhizo", "--model", models[0].id, "--no-session", "--offline",
        "--no-extensions", "--no-mcp", "--no-approve", "--no-context-files", "--no-skills",
        "--no-prompt-templates", "--no-themes", "--no-tools"], options);
    }
  } finally {
    await rm(home, { recursive: true, force: true });
  }
}

async function main() {
  const [, , client, ...extra] = process.argv;
  if (!["pi", "roam"].includes(client) || extra.length || process.platform === "win32" ||
      !process.stdin.isTTY || !process.stdout.isTTY || !process.stderr.isTTY) {
    console.error("Use a private POSIX terminal and run node scripts/pi-session.mjs pi or node scripts/pi-session.mjs roam.");
    process.exitCode = 1;
    return;
  }
  if (client === "roam") await access("/usr/bin/printenv", constants.X_OK);
  const terminal = createInterface({ input: process.stdin, output: process.stdout });
  try {
    const target = process.env.RHIZO_PI_ORIGIN ?? await terminal.question("Trusted Rhizo Worker origin (https) > ");
    await session(client, target, async (consoleUrl, code) => {
      console.log("Check this address against your trusted Rhizo console before approving.\n" + consoleUrl);
      console.log("Approve this pairing code for this device only.\n" + code);
      await terminal.question("Press Enter after approval. This temporary session is removed on exit. ");
      terminal.close();
    });
  } finally {
    terminal.close();
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().catch(() => {
    // Do not print request details, client environment or response bodies.
    console.error("Session failed. Check the Worker origin, approval and client installation. Revoke unused access in Model operations.");
    process.exitCode = 1;
  });
}
