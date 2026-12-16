/**
 * Isolated staging Worker entrypoint for the Lupine durable session control plane.
 *
 * Binds exclusively to staging resources (`lupine-durable-staging-artifacts` R2
 * and `DurableSessionLedgerDO` transactional SQLite storage) so live Stage 3
 * rehearsals never touch production `glim-think-v1`, `glim-ledger`, or
 * `glim-artifacts`.
 */
import { DurableObject } from "cloudflare:workers";
import { checkAccess, isGatedRoute } from "./middleware/access";
import {
  handleDurableSessionRoute,
  resolveDurableOperatorAuthFromRequest,
} from "./research/durableSessionControl";
import { DurableRunReconcilerWorkflow } from "./research/durableRunReconcilerWorkflow";
import type { Env } from "./types";

export { DurableRunReconcilerWorkflow };

interface SerializedSqlOperation {
  op: "first" | "all" | "run";
  sql: string;
  bindings: unknown[];
  colName?: string;
}

interface StagingEnv extends Env {
  DURABLE_LEDGER: DurableObjectNamespace;
}

function classifyDml(sql: string): boolean {
  const trimmed = sql.replace(/\/\*[\s\S]*?\*\/|--.*$/gm, "").trim();
  return /^(INSERT|UPDATE|DELETE|REPLACE)\b/i.test(trimmed);
}

function normalizeBindingValue(value: unknown): string | number | ArrayBuffer | null {
  if (value === undefined || value === null) return null;
  if (typeof value === "boolean") return value ? 1 : 0;
  if (typeof value === "number" || typeof value === "string") return value;
  if (value instanceof ArrayBuffer) return value;
  if (ArrayBuffer.isView(value)) {
    const out = new ArrayBuffer(value.byteLength);
    new Uint8Array(out).set(new Uint8Array(value.buffer, value.byteOffset, value.byteLength));
    return out;
  }
  return JSON.stringify(value);
}

export class DurableSessionLedgerDO extends DurableObject {
  private initialized = false;

  private ensureForeignKeys(): void {
    if (this.initialized) return;
    this.ctx.storage.sql.exec("PRAGMA foreign_keys = ON;");
    this.initialized = true;
  }

  private runSingle(item: SerializedSqlOperation): Record<string, unknown> {
    this.ensureForeignKeys();
    const args = item.bindings.map(normalizeBindingValue);
    const cursor = this.ctx.storage.sql.exec(item.sql, ...args);
    const rows = cursor.toArray() as Array<Record<string, unknown>>;

    if (item.op === "first") {
      const row = rows[0] ?? null;
      if (!row) return { value: null };
      if (item.colName !== undefined) {
        return { value: row[item.colName] ?? null };
      }
      return { value: row };
    }

    if (item.op === "all") {
      return {
        results: rows,
        success: true,
        meta: {
          duration: 0,
          changes: 0,
          last_row_id: 0,
          changed_db: false,
          size_after: 0,
          rows_read: rows.length,
          rows_written: 0,
        },
      };
    }

    const isDml = classifyDml(item.sql);
    let changes = 0;
    let lastRowId = 0;
    if (isDml) {
      const changeRows = this.ctx.storage.sql.exec("SELECT changes() AS c, last_insert_rowid() AS id").toArray() as Array<{
        c?: number;
        id?: number;
      }>;
      changes = Number(changeRows[0]?.c ?? 0);
      lastRowId = Number(changeRows[0]?.id ?? 0);
    }

    return {
      results: rows,
      success: true,
      meta: {
        duration: 0,
        changes,
        last_row_id: lastRowId,
        changed_db: changes > 0,
        size_after: 0,
        rows_read: rows.length,
        rows_written: changes,
      },
    };
  }

  async fetch(request: Request): Promise<Response> {
    try {
      const url = new URL(request.url);
      if (url.pathname === "/query" && request.method === "POST") {
        const body = (await request.json()) as SerializedSqlOperation;
        const out = this.runSingle(body);
        return Response.json(out);
      }
      if (url.pathname === "/batch" && request.method === "POST") {
        const body = (await request.json()) as { operations: SerializedSqlOperation[] };
        const results = this.ctx.storage.transactionSync(() =>
          body.operations.map((op) => this.runSingle(op)),
        );
        return Response.json({ results });
      }
      return Response.json({ error: "not_found" }, { status: 404 });
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      return Response.json({ error: message }, { status: 500 });
    }
  }
}

interface BoundRemoteStatement extends D1PreparedStatement {
  __serialize(op: "first" | "all" | "run", colName?: string): SerializedSqlOperation;
}

export function createDurableObjectD1Adapter(stub: DurableObjectStub): D1Database {
  async function sendSingle<T>(operation: SerializedSqlOperation): Promise<T> {
    const resp = await stub.fetch("https://durable-ledger.internal/query", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(operation),
    });
    const payload = (await resp.json()) as Record<string, unknown>;
    if (!resp.ok) {
      throw new Error(String(payload.error ?? `Durable ledger HTTP ${resp.status}`));
    }
    return payload as unknown as T;
  }

  function makeStatement(sql: string, bindings: unknown[] = []): BoundRemoteStatement {
    const stmt = {
      bind: (...args: unknown[]) => makeStatement(sql, [...bindings, ...args]),
      first: async <T = unknown>(colName?: string): Promise<T | null> => {
        const res = await sendSingle<{ value: T | null }>({
          op: "first",
          sql,
          bindings,
          colName,
        });
        return res.value ?? null;
      },
      all: async <T = Record<string, unknown>>(): Promise<D1Result<T>> => {
        return sendSingle<D1Result<T>>({ op: "all", sql, bindings });
      },
      run: async (): Promise<D1Result<unknown>> => {
        return sendSingle<D1Result<unknown>>({ op: "run", sql, bindings });
      },
      raw: async <T = unknown[]>(): Promise<T[]> => {
        const res = await sendSingle<D1Result<Record<string, unknown>>>({ op: "all", sql, bindings });
        return (res.results ?? []).map((row) => Object.values(row)) as unknown as T[];
      },
      __serialize: (op: "first" | "all" | "run", colName?: string): SerializedSqlOperation => ({
        op,
        sql,
        bindings,
        colName,
      }),
    };
    return stmt as unknown as BoundRemoteStatement;
  }

  return {
    prepare: (sql: string) => makeStatement(sql),
    batch: async <T = unknown>(statements: D1PreparedStatement[]): Promise<D1Result<T>[]> => {
      const operations = statements.map((s) =>
        (s as unknown as BoundRemoteStatement).__serialize("run"),
      );
      const resp = await stub.fetch("https://durable-ledger.internal/batch", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ operations }),
      });
      const payload = (await resp.json()) as { results?: D1Result<T>[]; error?: string };
      if (!resp.ok) {
        throw new Error(String(payload.error ?? `Durable ledger batch HTTP ${resp.status}`));
      }
      return payload.results ?? [];
    },
    exec: async (sql: string) => {
      await sendSingle({ op: "run", sql, bindings: [] });
      return { count: 1, duration: 0 };
    },
    dump: async () => new ArrayBuffer(0),
    withSession: () => {
      throw new Error("withSession not required on staging DO adapter");
    },
  } as unknown as D1Database;
}

export default {
  async fetch(request: Request, rawEnv: StagingEnv): Promise<Response> {
    const url = new URL(request.url);
    if (url.pathname === "/health" && request.method === "GET") {
      return Response.json({
        ok: true,
        environment: "staging",
        service: "lupine-durable-staging",
        session_pull_enabled: rawEnv.SESSION_PULL_ENABLED === "true",
      });
    }

    const doId = rawEnv.DURABLE_LEDGER.idFromName("staging-primary-v1");
    const stub = rawEnv.DURABLE_LEDGER.get(doId);
    const env: Env = {
      ...rawEnv,
      LEDGER: createDurableObjectD1Adapter(stub),
    };

    if (isGatedRoute(url.pathname, request.method)) {
      const allowedEmails = rawEnv.ADMIN_EMAIL ? [rawEnv.ADMIN_EMAIL] : [];
      const denial = await checkAccess(request, env, allowedEmails);
      if (denial) return denial;
    }

    const durableAuth = await resolveDurableOperatorAuthFromRequest(request, env);
    let bodyText = "";
    let rawBodyBytes: Uint8Array | null = null;
    if (request.method === "PUT") {
      const contentLen = Number(request.headers.get("content-length") ?? "0");
      if (Number.isFinite(contentLen) && contentLen > 67_108_864) {
        return Response.json(
          { error: "Multipart chunk exceeds 64 MiB limit", reason_code: "chunk_too_large" },
          { status: 413 },
        );
      }
      rawBodyBytes = new Uint8Array(await request.arrayBuffer());
    } else if (request.method === "POST" || request.method === "PATCH") {
      bodyText = await request.text();
    }
    const response = await handleDurableSessionRoute(
      env,
      url,
      request.method,
      bodyText,
      durableAuth,
      undefined,
      rawBodyBytes,
    );

    if (response) return response;
    return Response.json({ error: "not_found" }, { status: 404 });
  },
};
