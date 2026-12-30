import { spawnSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname } from "node:path";

const profiles = ["tsconfig", "tsconfig.test", "tsconfig.workspace-client", "tsconfig.workspace-client.test"]
  .map(name => [name, ["tsc", "-p", name + ".json", "--pretty", "false", "--extendedDiagnostics"]]);

const results = [];
for (const [name, command] of profiles) {
  const started = performance.now();
  const child = spawnSync(command[0], command.slice(1), {
    cwd: process.cwd(),
    shell: process.platform === "win32",
    encoding: "utf8",
    timeout: 120_000,
  });
  const durationMs = Math.round(performance.now() - started);
  results.push({
    name,
    command: command.join(" "),
    status: child.status,
    signal: child.signal,
    duration_ms: durationMs,
    timed_out: child.error?.code === "ETIMEDOUT",
    stdout_tail: (child.stdout ?? "").slice(-2000),
    stderr_tail: (child.stderr ?? "").slice(-2000),
  });
}

const out = "target/lint-profile.json";
mkdirSync(dirname(out), { recursive: true });
writeFileSync(out, JSON.stringify({ generated_at: new Date().toISOString(), results }, null, 2));
console.log(out);
for (const result of results) {
  console.log(`${result.name}: ${result.duration_ms}ms status=${result.status} timeout=${result.timed_out}`);
}

const failed = results.some((result) => result.status !== 0 || result.timed_out);
process.exit(failed ? 1 : 0);
