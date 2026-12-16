/**
 * OpenTelemetry tracing wrappers for Cloudflare Workers storage bindings.
 *
 * Use `traceD1(env.LEDGER)`, `traceKV(env.CONFIG)`, and `traceR2(env.ARTIFACTS)`
 * to get drop-in replacements that auto-emit spans for every operation.
 *
 * Every method invocation MUST go through `target[prop](...args)` rather than
 * `fn.call(target, ...)` or `fn.bind(target)`: under `@microlabs/otel-cf-workers`
 * (`instrument()` / `instrumentDO()`), bindings are already wrapped in OTel
 * proxies whose `get("call")` / `get("bind")` traps bypass `proxyHandler.apply`
 * (`unwrap(thisArg)`), passing a Proxy as `this` to native `workerd` classes
 * that enforce ES2022 private fields (`D1Database.#alwaysPrimarySession`).
 */

import { trace, SpanStatusCode, type Span } from "@opentelemetry/api";

const STORAGE_TRACER_NAME = "glim-think.storage";
const TRACED_STORAGE_SYM = Symbol.for("glim-think.traced-storage");
const RAW_TARGET_SYM = Symbol.for("glim-think.traced-raw-target");

function isAlreadyTraced(obj: unknown): boolean {
  return Boolean(
    obj &&
      (typeof obj === "object" || typeof obj === "function") &&
      (obj as Record<symbol, unknown>)[TRACED_STORAGE_SYM] === true,
  );
}

function unwrapTraced<T>(obj: T): T {
  let cur: unknown = obj;
  while (
    cur &&
    (typeof cur === "object" || typeof cur === "function") &&
    RAW_TARGET_SYM in (cur as object)
  ) {
    cur = (cur as Record<symbol, unknown>)[RAW_TARGET_SYM];
  }
  return cur as T;
}

// ─── D1 ───

function tracedD1Statement(stmt: D1PreparedStatement, sql: string): D1PreparedStatement {
  if (!stmt || isAlreadyTraced(stmt)) return stmt;
  const tracer = trace.getTracer(STORAGE_TRACER_NAME);
  return new Proxy(stmt, {
    get(target, prop) {
      if (prop === TRACED_STORAGE_SYM) return true;
      if (prop === RAW_TARGET_SYM) return target;

      const value = (target as unknown as Record<PropertyKey, unknown>)[prop];
      if (typeof value !== "function") return value;
      if (typeof prop === "symbol") {
        return (...args: unknown[]) =>
          (target as unknown as Record<PropertyKey, (...a: unknown[]) => unknown>)[prop](...args);
      }

      if (prop === "bind") {
        return (...args: unknown[]) => {
          const bound = (
            target as unknown as { bind: (...a: unknown[]) => D1PreparedStatement }
          ).bind(...args);
          return tracedD1Statement(bound, sql);
        };
      }

      const asyncMethods = ["all", "first", "run", "raw"];
      if (!asyncMethods.includes(prop)) {
        return (...args: unknown[]) =>
          (target as unknown as Record<string, (...a: unknown[]) => unknown>)[prop](...args);
      }

      return (...args: unknown[]) => {
        const method = prop;
        return tracer.startActiveSpan("db.query", async (span: Span) => {
          span.setAttribute("db.system", "d1");
          span.setAttribute("db.statement", sql.slice(0, 500));
          span.setAttribute("db.operation", method);
          const start = performance.now();
          try {
            const result = await (
              target as unknown as Record<string, (...a: unknown[]) => unknown>
            )[method](...args);
            if (method === "all" && result && typeof result === "object" && "results" in result) {
              span.setAttribute(
                "db.response.returned_rows",
                (result as { results: unknown[] }).results.length,
              );
            }
            span.setStatus({ code: SpanStatusCode.OK });
            return result;
          } catch (err) {
            span.recordException(err as Error);
            span.setStatus({ code: SpanStatusCode.ERROR, message: String(err) });
            throw err;
          } finally {
            span.setAttribute("db.query.duration_ms", Math.round(performance.now() - start));
            span.end();
          }
        });
      };
    },
  });
}

export function traceD1(db: D1Database): D1Database {
  if (!db || isAlreadyTraced(db)) return db;
  const tracer = trace.getTracer(STORAGE_TRACER_NAME);
  return new Proxy(db, {
    get(target, prop) {
      if (prop === TRACED_STORAGE_SYM) return true;
      if (prop === RAW_TARGET_SYM) return target;

      const value = (target as unknown as Record<PropertyKey, unknown>)[prop];
      if (typeof value !== "function") return value;
      if (typeof prop === "symbol") {
        return (...args: unknown[]) =>
          (target as unknown as Record<PropertyKey, (...a: unknown[]) => unknown>)[prop](...args);
      }

      if (prop === "prepare") {
        return (sql: string) => {
          const stmt = (
            target as unknown as { prepare: (q: string) => D1PreparedStatement }
          ).prepare(sql);
          return tracedD1Statement(stmt, sql);
        };
      }

      if (prop === "batch" || prop === "exec") {
        return (...args: unknown[]) => {
          const method = prop;
          const callArgs =
            method === "batch" && Array.isArray(args[0])
              ? [(args[0] as unknown[]).map((s) => unwrapTraced(s)), ...args.slice(1)]
              : args;
          return tracer.startActiveSpan("db.query", async (span: Span) => {
            span.setAttribute("db.system", "d1");
            span.setAttribute("db.operation", method);
            const start = performance.now();
            try {
              const result = await (
                target as unknown as Record<string, (...a: unknown[]) => unknown>
              )[method](...callArgs);
              span.setStatus({ code: SpanStatusCode.OK });
              return result;
            } catch (err) {
              span.recordException(err as Error);
              span.setStatus({ code: SpanStatusCode.ERROR, message: String(err) });
              throw err;
            } finally {
              span.setAttribute("db.query.duration_ms", Math.round(performance.now() - start));
              span.end();
            }
          });
        };
      }

      return (...args: unknown[]) =>
        (target as unknown as Record<string, (...a: unknown[]) => unknown>)[prop](...args);
    },
  });
}

// ─── KV ───

export function traceKV(kv: KVNamespace): KVNamespace {
  if (!kv || isAlreadyTraced(kv)) return kv;
  const tracer = trace.getTracer(STORAGE_TRACER_NAME);
  return new Proxy(kv, {
    get(target, prop) {
      if (prop === TRACED_STORAGE_SYM) return true;
      if (prop === RAW_TARGET_SYM) return target;

      const value = (target as unknown as Record<PropertyKey, unknown>)[prop];
      if (typeof value !== "function") return value;
      if (typeof prop === "symbol") {
        return (...args: unknown[]) =>
          (target as unknown as Record<PropertyKey, (...a: unknown[]) => unknown>)[prop](...args);
      }

      const tracedMethods = ["get", "put", "delete", "list"];
      if (!tracedMethods.includes(prop)) {
        return (...args: unknown[]) =>
          (target as unknown as Record<string, (...a: unknown[]) => unknown>)[prop](...args);
      }

      return (...args: unknown[]) => {
        const method = prop;
        const key = typeof args[0] === "string" ? args[0] : undefined;
        return tracer.startActiveSpan(`kv.${method}`, async (span: Span) => {
          span.setAttribute("db.system", "kv");
          span.setAttribute("kv.operation", method);
          if (key) span.setAttribute("kv.key", sanitizeKey(key));
          const start = performance.now();
          try {
            const result = await (
              target as unknown as Record<string, (...a: unknown[]) => unknown>
            )[method](...args);
            span.setStatus({ code: SpanStatusCode.OK });
            return result;
          } catch (err) {
            span.recordException(err as Error);
            span.setStatus({ code: SpanStatusCode.ERROR, message: String(err) });
            throw err;
          } finally {
            span.setAttribute("kv.duration_ms", Math.round(performance.now() - start));
            span.end();
          }
        });
      };
    },
  });
}

/**
 * Idempotently wrap storage bindings on an Env object in one call.
 */
export function traceEnv(env: {
  LEDGER?: D1Database;
  CONFIG?: KVNamespace;
  ARTIFACTS?: R2Bucket;
}): void {
  if (env.LEDGER && !isAlreadyTraced(env.LEDGER)) {
    env.LEDGER = traceD1(env.LEDGER);
  }
  if (env.CONFIG && !isAlreadyTraced(env.CONFIG)) {
    env.CONFIG = traceKV(env.CONFIG);
  }
  if (env.ARTIFACTS && !isAlreadyTraced(env.ARTIFACTS)) {
    env.ARTIFACTS = traceR2(env.ARTIFACTS);
  }
}

function sanitizeKey(key: string): string {
  const parts = key.split("/");
  if (parts.length <= 6) return key;
  return [...parts.slice(0, 3), "...", ...parts.slice(-3)].join("/");
}

// ─── R2 ───

function tracedR2ObjectBody(body: R2ObjectBody, key: string): R2ObjectBody {
  if (!body || isAlreadyTraced(body)) return body;
  const tracer = trace.getTracer(STORAGE_TRACER_NAME);
  return new Proxy(body, {
    get(target, prop) {
      if (prop === TRACED_STORAGE_SYM) return true;
      if (prop === RAW_TARGET_SYM) return target;

      const value = (target as unknown as Record<PropertyKey, unknown>)[prop];
      if (typeof value !== "function") return value;
      if (typeof prop === "symbol") {
        return (...args: unknown[]) =>
          (target as unknown as Record<PropertyKey, (...a: unknown[]) => unknown>)[prop](...args);
      }

      const tracedMethods = ["arrayBuffer", "text", "json", "blob"];
      if (!tracedMethods.includes(prop)) {
        return (...args: unknown[]) =>
          (target as unknown as Record<string, (...a: unknown[]) => unknown>)[prop](...args);
      }

      return (...args: unknown[]) => {
        const method = prop;
        return tracer.startActiveSpan(`r2.body.${method}`, async (span: Span) => {
          span.setAttribute("db.system", "r2");
          span.setAttribute("r2.key", sanitizeKey(key));
          span.setAttribute("r2.operation", `body.${method}`);
          const start = performance.now();
          try {
            const result = await (
              target as unknown as Record<string, (...a: unknown[]) => unknown>
            )[method](...args);
            span.setStatus({ code: SpanStatusCode.OK });
            return result;
          } catch (err) {
            span.recordException(err as Error);
            span.setStatus({ code: SpanStatusCode.ERROR, message: String(err) });
            throw err;
          } finally {
            span.setAttribute("r2.duration_ms", Math.round(performance.now() - start));
            span.end();
          }
        });
      };
    },
  });
}

export function traceR2(bucket: R2Bucket): R2Bucket {
  if (!bucket || isAlreadyTraced(bucket)) return bucket;
  const tracer = trace.getTracer(STORAGE_TRACER_NAME);
  return new Proxy(bucket, {
    get(target, prop) {
      if (prop === TRACED_STORAGE_SYM) return true;
      if (prop === RAW_TARGET_SYM) return target;

      const value = (target as unknown as Record<PropertyKey, unknown>)[prop];
      if (typeof value !== "function") return value;
      if (typeof prop === "symbol") {
        return (...args: unknown[]) =>
          (target as unknown as Record<PropertyKey, (...a: unknown[]) => unknown>)[prop](...args);
      }

      const tracedMethods = ["get", "put", "head", "delete", "list"];
      if (!tracedMethods.includes(prop)) {
        return (...args: unknown[]) =>
          (target as unknown as Record<string, (...a: unknown[]) => unknown>)[prop](...args);
      }

      return (...args: unknown[]) => {
        const method = prop;
        const key = typeof args[0] === "string" ? args[0] : undefined;
        return tracer.startActiveSpan(`r2.${method}`, async (span: Span) => {
          span.setAttribute("db.system", "r2");
          span.setAttribute("r2.operation", method);
          if (key) span.setAttribute("r2.key", sanitizeKey(key));
          const start = performance.now();
          try {
            const result = await (
              target as unknown as Record<string, (...a: unknown[]) => unknown>
            )[method](...args);
            if (method === "put" && result && typeof result === "object" && "size" in result) {
              span.setAttribute("r2.object.size", (result as { size: number }).size);
            }
            if (method === "get" && result) {
              span.setAttribute("r2.object.size", (result as R2ObjectBody).size);
              span.setStatus({ code: SpanStatusCode.OK });
              return tracedR2ObjectBody(result as R2ObjectBody, key ?? "unknown");
            }
            span.setStatus({ code: SpanStatusCode.OK });
            return result;
          } catch (err) {
            span.recordException(err as Error);
            span.setStatus({ code: SpanStatusCode.ERROR, message: String(err) });
            throw err;
          } finally {
            span.setAttribute("r2.duration_ms", Math.round(performance.now() - start));
            span.end();
          }
        });
      };
    },
  });
}
