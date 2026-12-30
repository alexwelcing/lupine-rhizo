// One API-triggered execution per fixed instance. Poll receipts only. Never
// retry a POST, relay a caller-supplied command or log a Workflow payload.
import { setTimeout as wait } from "node:timers/promises";
import { isDeepStrictEqual } from "node:util";
import { check } from "../account.mjs";
import { callers } from "./plan.mjs";
import { phases } from "../tools/pilotSpec.ts";

const path = caller => "/workflows/" + caller.workflow + "/instances";
export async function empty(api, caller) {
  const rows = await api(path(caller), { label: "Prior instances" });
  check(Array.isArray(rows) && !rows.length, "Already invoked");
}

export async function handoff(api) {
  const [scout, critic] = callers;
  await receipt(api, phases[0]);
  const rows = await api(path(scout), { label: "Scout instances" });
  check(rows.length === 1 && rows[0].id === phases[0][1] && rows[0].status === "complete", "Unexpected instance");
  await empty(api, critic);
}

export async function receipt(api, phase, invoke = false) {
  const [role, instance, calls] = phase;
  const caller = callers.find(c => c.agent === role);
  check(caller && phases.includes(phase), "Invalid instance");
  const base = path(caller);
  if (invoke) {
    const created = await api(base, { method: "POST", label: "Private invocation",
      body: { instance_id: instance, params: {} } });
    check(created.id === instance, "Unexpected instance");
  }
  for (let i = 0; i < (invoke ? 25 : 1); i++) {
    const detail = await api(base + "/" + instance, { label: "Private receipt" });
    if (detail.status === "complete") {
      const steps = detail.steps?.filter(s => s.type === "step");
      const step = steps?.[0];
      const output = typeof step?.output === "string" ? JSON.parse(step.output) : step?.output;
      // Workflow instance logs append a counter to step names (also in
      // workerd's getCount). Exactly one execution of this step is allowed.
      const counted = step?.name === "verified review-1";
      const flags = {
        completed: detail.success === true, api: detail.trigger?.source === "api",
        single: steps?.length === 1, name: counted || step?.name === "verified review",
        success: step?.success === true, attempts: step?.attempts?.length === 1,
        attemptPassed: step?.attempts?.[0]?.success === true,
        output: isDeepStrictEqual(output, { role, instance, calls, passed: true }),
      };
      console.log("Workflow receipt", "counted", counted, JSON.stringify(flags));
      check(Object.values(flags).every(Boolean), "Receipt mismatch");
      console.log("Workflow verified", role, instance, calls);
      return;
    }
    check(invoke && ["queued","running","waiting"].includes(detail.status), "Private phase incomplete");
    await wait(2000);
  }
  throw Error("Missing receipt");
}
