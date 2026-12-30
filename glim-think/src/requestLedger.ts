import type { Env } from "./types";

// traceEnv assigns a D1 wrapper tied to the current handler's trace context.
// A later, private WorkerEntrypoint may share the same binding object without
// that context. Shadow only LEDGER. Copying all bindings would also create
// fresh CONFIG proxies and lose isolate-local literature cooldowns.
export function requestLedger(env: Env): Env {
  let ledger = env.LEDGER;
  return new Proxy(env, {
    get(target, key) {
      return key === "LEDGER" ? ledger : Reflect.get(target, key);
    },
    set(target, key, value) {
      if (key !== "LEDGER") return Reflect.set(target, key, value);
      ledger = value;
      return true;
    },
  });
}
