/**
 * Validate the private models.json consumed by Pi and Pi Roam.
 * Never read provider logins, run substitutions or print endpoint details.
 */
import { readFileSync, lstatSync } from "node:fs";
import { piProfile, profileFingerprint } from "./piProfile.js";

try {
  const file = process.argv[2];
  if (file) {
    const entry = lstatSync(file);
    if (!entry.isFile() || entry.size > 16384) throw new Error();
  }
  const settings = { RHIZO_PI_MODELS: file ? readFileSync(file, "utf8") : process.env.RHIZO_PI_MODELS };
  const profile = piProfile(settings);
  if (!profile) throw new Error();
  const fingerprint = await profileFingerprint(settings);
  console.log(JSON.stringify({
    valid: true, sharedJudge: profile.primary === profile.judge,
    fingerprint, requests: 0, accountAccess: "unverified",
  }));
} catch {
  console.error("Invalid private Pi profile. See docs/model-operations.md.");
  process.exitCode = 1;
}
