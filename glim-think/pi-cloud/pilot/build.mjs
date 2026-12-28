// Build without credentials. Only the reviewed phase table and a fixed role
// enter the module. No Wrangler configuration or local environment injection.
import { build } from "esbuild";
import { createHash } from "node:crypto";
import { mkdir, writeFile } from "node:fs/promises";
import { pathToFileURL } from "node:url";
import { callers } from "./plan.mjs";

export async function bundleCaller(agent) {
  if (!callers.some(c => c.agent === agent)) throw Error("Unknown pilot role");
  const result = await build({
    absWorkingDir: import.meta.dirname, entryPoints: ["../tools/reviewPilot.ts"],
    define: { PILOT_ROLE: JSON.stringify(agent) }, bundle: true, write: false,
    format: "esm", platform: "browser", target: "esnext", conditions: ["workerd","worker"],
    external: ["cloudflare:workers"], minify: true, legalComments: "none", metafile: true,
  });
  const [output] = Object.values(result.metafile.outputs);
  if (result.outputFiles.length !== 1 || output.exports.join() !== "PanelReview" ||
      output.imports.some(i => i.path !== "cloudflare:workers")) throw Error("Unknown pilot module");
  return result.outputFiles[0].text;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  await mkdir(".wrangler/pilot", { recursive: true });
  for (const { agent } of callers) {
    const module = await bundleCaller(agent);
    await writeFile(".wrangler/pilot/" + agent + ".js", module);
    console.log(agent, createHash("sha256").update(module).digest("hex"));
  }
}
