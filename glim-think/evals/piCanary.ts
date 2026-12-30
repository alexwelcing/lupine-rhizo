import { openSession } from "./managed.js";
import { checkRoute } from "./piJudge.js";

// Release only. The Worker substitutes the fixed check prompt on both routes.
try {
  await openSession(process.env, "check");
  delete process.env.INTERNAL_TASK_TOKEN;
  console.log("Verified matching Pi profile and temporary grant");
  for (const role of ["primary", "judge"] as const) {
    const text = await checkRoute(role);
    if (!/^ok[.!]?$/i.test(text)) throw new Error();
    console.log("Verified Pi streamed completion for " + role);
  }
} catch {
  console.error("Pi release check failed");
  process.exitCode = 1;
}
