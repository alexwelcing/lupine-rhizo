import { describe, expect, it } from "vitest";
import { traceEnv } from "../storage";

/**
 * Exact replica of `@microlabs/otel-cf-workers`'s `wrap` + `instrumentD1`
 * Proxy architecture (`Symbol("unwrap")`, `passthroughGet` binding `.call`
 * to the unwrapped function without unwrapping `thisArg`, and `else if (prop === "bind")`).
 */
const otelUnwrapSym = Symbol("unwrap");

function isOtelWrapped(item: unknown): boolean {
  return Boolean(item && (item as Record<symbol, unknown>)[otelUnwrapSym]);
}

function otelUnwrap<T>(item: T): T {
  return isOtelWrapped(item)
    ? ((item as unknown as Record<symbol, unknown>)[otelUnwrapSym] as T)
    : item;
}

function otelWrap<T extends object>(
  item: T,
  handler: ProxyHandler<T>,
  autoPassthrough = true,
): T {
  if (isOtelWrapped(item) || item === null || (typeof item !== "object" && typeof item !== "function")) {
    return item;
  }
  const proxyHandler: ProxyHandler<T> = {
    get(target, prop, receiver) {
      if (prop === otelUnwrapSym) return item;
      if (handler.get) return handler.get(target, prop, receiver);
      if (prop === "bind") return () => receiver;
      if (autoPassthrough) {
        const unwrappedTarget = otelUnwrap(target);
        const value = Reflect.get(unwrappedTarget, prop);
        if (typeof value === "function") {
          return value.bind(unwrappedTarget);
        }
        return value;
      }
      return undefined;
    },
    apply(target, thisArg, argArray) {
      if (handler.apply) {
        return handler.apply(otelUnwrap(target), otelUnwrap(thisArg), argArray);
      }
      return Reflect.apply(otelUnwrap(target) as CallableFunction, otelUnwrap(thisArg), argArray);
    },
  };
  return new Proxy(item, proxyHandler);
}

function simulateOtelInstrumentD1<T extends object>(database: T): T {
  return otelWrap(database, {
    get(target, prop, receiver) {
      const fn = Reflect.get(target, prop, receiver);
      if (typeof fn === "function") {
        return otelWrap(fn as CallableFunction, {
          apply(fnTarget, thisArg, argArray) {
            const res = Reflect.apply(fnTarget, thisArg, argArray);
            if (prop === "prepare" && res && typeof res === "object") {
              return simulateOtelInstrumentD1(res);
            }
            return res;
          },
        }) as unknown;
      }
      return fn;
    },
  });
}

function simulateOtelInstrumentEnv<E extends Record<string, unknown>>(rawEnv: E): E {
  return new Proxy(rawEnv, {
    get(target, prop, receiver) {
      const item = Reflect.get(target, prop, receiver);
      if (item && typeof item === "object" && "prepare" in item && "exec" in item) {
        return simulateOtelInstrumentD1(item);
      }
      return item;
    },
  });
}

class WorkerdNativePreparedStatement {
  #sql: string;
  #params: unknown[];

  constructor(sql: string, params: unknown[] = []) {
    this.#sql = sql;
    this.#params = params;
  }

  get statement(): string {
    return this.#sql;
  }

  bind(...values: unknown[]): WorkerdNativePreparedStatement {
    return new WorkerdNativePreparedStatement(this.#sql, values);
  }

  async first<T>(): Promise<T | null> {
    return { sql: this.#sql, params: this.#params, ok: true } as unknown as T;
  }

  async all<T>(): Promise<{ results: T[]; meta: Record<string, number | boolean> }> {
    return {
      results: [{ sql: this.#sql, params: this.#params } as unknown as T],
      meta: {
        rows_read: 1,
        rows_written: 0,
        duration: 1,
        size_after: 1024,
        last_row_id: 0,
        changed_db: false,
        changes: 0,
      },
    };
  }

  async run(): Promise<{ success: boolean; meta: Record<string, number | boolean> }> {
    return {
      success: true,
      meta: {
        rows_read: 0,
        rows_written: 1,
        duration: 1,
        size_after: 1024,
        last_row_id: 1,
        changed_db: true,
        changes: 1,
      },
    };
  }
}

class WorkerdNativeD1Database {
  #alwaysPrimarySession = {
    prepare: (query: string) => new WorkerdNativePreparedStatement(query),
    batch: async (stmts: WorkerdNativePreparedStatement[]) =>
      Promise.all(stmts.map((s) => s.all())),
  };

  prepare(query: string): WorkerdNativePreparedStatement {
    return this.#alwaysPrimarySession.prepare(query);
  }

  async batch(statements: WorkerdNativePreparedStatement[]) {
    return this.#alwaysPrimarySession.batch(statements);
  }

  async exec(_query: string) {
    void this.#alwaysPrimarySession;
    return { count: 1, duration: 1 };
  }

  withSession(_constraint?: string) {
    return this.#alwaysPrimarySession;
  }
}

describe("traceEnv under OTel D1 proxy wrapping", () => {
  it("preserves ES2022 private field receiver (#alwaysPrimarySession) across repeated isolate requests", async () => {
    const rawEnv = {
      LEDGER: new WorkerdNativeD1Database() as unknown as D1Database,
      CONFIG: {
        get: async (k: string) => `val:${k}`,
        put: async () => undefined,
        delete: async () => undefined,
        list: async () => ({ keys: [], list_complete: true, cacheStatus: null }),
      } as unknown as KVNamespace,
      ARTIFACTS: {
        get: async () => null,
        put: async () => ({ size: 4 }),
        head: async () => null,
        delete: async () => undefined,
        list: async () => ({ objects: [], truncated: false }),
      } as unknown as R2Bucket,
    };

    for (let i = 0; i < 3; i += 1) {
      const env = simulateOtelInstrumentEnv(rawEnv);
      traceEnv(env);
      const firstRow = await env.LEDGER.prepare("SELECT 1").first<{ ok: boolean }>();
      const boundRows = await env.LEDGER.prepare("SELECT ?1").bind("alpha").all();
      const batchRes = await env.LEDGER.batch([
        env.LEDGER.prepare("INSERT INTO t VALUES (?1)").bind("x"),
        env.LEDGER.prepare("SELECT COUNT(*) FROM t"),
      ]);
      await env.LEDGER.exec("PRAGMA quick_check");
      const session = env.LEDGER.withSession("first-primary");
      expect(session).toBeTruthy();
      const kvVal = await env.CONFIG.get("k1");
      expect({
        ok: firstRow?.ok ?? false,
        boundCount: boundRows.results.length,
        batchCount: batchRes.length,
        kvVal,
      }).toEqual({
        ok: true,
        boundCount: 1,
        batchCount: 2,
        kvVal: "val:k1",
      });
    }
  });
});
