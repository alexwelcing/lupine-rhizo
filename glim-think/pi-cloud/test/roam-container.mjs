// Build the actual image first. The second, test-only image permits a local
// diagnostic plugin that the shipped device policy explicitly refuses.
import { spawnSync } from "node:child_process";
import { resolve } from "node:path";

function docker(args, input) {
  const result = spawnSync("docker", args, { input, stdio: [input ? "pipe" : "ignore", "inherit", "inherit"], timeout: 150_000 });
  if (result.error) throw result.error;
  if (result.status !== 0) process.exit(result.status ?? 1);
}
const options = [
  "run", "--rm", "--pull=never", "--network", "none", "--read-only",
  "--user", "node", "--tmpfs", "/tmp:rw,mode=1777,size=256m",
  "--add-host", "rhizo.internal:127.0.0.1",
  "--volume", resolve(import.meta.dirname, "roam-inside.mjs") + ":/test.mjs:ro",
];
docker([...options, "rhizo-pi-roam:local", "node", "/test.mjs", "locked"]);
for (const profile of ["primary", "google"]) {
  const image = profile === "google" ? "rhizo-pi-roam:google" : "rhizo-pi-roam:local";
  if (profile === "google") docker(["build", "-t", image, "--build-arg", "PI_GOOGLE_PROFILE=enabled", "roam"]);
  docker(["build", "--network=none", "-t", "rhizo-pi-roam:fixture", "-"], `
FROM ${image}
USER root
RUN node -e 'const p=require("/etc/pi/pi.json"); p.plugins.ownFolder=true; require("fs").writeFileSync("/etc/pi/pi.json", JSON.stringify(p))'
USER node
`);
  docker([...options, "--volume", resolve(import.meta.dirname, "../roam/test-plugin") + ":/app/test-plugin:ro",
    "rhizo-pi-roam:fixture", "node", "/test.mjs", profile]);
}
