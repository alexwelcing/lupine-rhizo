/**
 * Real in-memory SQLite D1Database + create-only R2Bucket test harness.
 *
 * Uses Node's built-in `node:sqlite` (`DatabaseSync(":memory:")`) via runtime
 * lookup so Worker-only TypeScript configs (`@cloudflare/workers-types`
 * without `@types/node`) compile cleanly under `--strict`.
 *
 * Unlike `stubLedger`, every SQL statement actually executes against SQLite
 * and returns accurate `meta.changes` counts, while `queries` records every
 * attempted read, DDL, and business-state write after initialization.
 */
import { vi } from "vitest";

type SqlValue = string | number | bigint | Uint8Array | null;

interface StatementSyncLike {
  all(...params: SqlValue[]): Array<Record<string, unknown>>;
  get(...params: SqlValue[]): Record<string, unknown> | undefined;
  run(...params: SqlValue[]): { changes: number | bigint; lastInsertRowid: number | bigint };
}

interface DatabaseSyncLike {
  exec(sql: string): void;
  prepare(sql: string): StatementSyncLike;
  close(): void;
}

interface NodeSqliteModule {
  DatabaseSync: new (location: string) => DatabaseSyncLike;
}

function loadNodeSqlite(): NodeSqliteModule {
  const proc = (globalThis as { process?: { getBuiltinModule?: (id: string) => unknown } }).process;
  const mod = proc?.getBuiltinModule?.("node:sqlite") as NodeSqliteModule | undefined;
  if (!mod?.DatabaseSync) {
    throw new Error("node:sqlite DatabaseSync is required for disposable SQLite D1 tests");
  }
  return mod;
}

export type RecordedSqlKind = "read" | "ddl" | "business_write";

export interface RecordedSqlQuery {
  kind: RecordedSqlKind;
  sql: string;
  bindings: readonly unknown[];
}

export function classifySqlStatement(sql: string): RecordedSqlKind {
  const trimmed = sql.replace(/\/\*[\s\S]*?\*\/|--.*$/gm, "").trim();
  if (/^(CREATE|ALTER|DROP)\b/i.test(trimmed)) return "ddl";
  if (/^(INSERT|UPDATE|DELETE|REPLACE)\b/i.test(trimmed)) return "business_write";
  return "read";
}

function normalizeSqlBindings(bindings: readonly unknown[]): SqlValue[] {
  return bindings.map((value) => {
    if (value === undefined || value === null) return null;
    if (typeof value === "boolean") return value ? 1 : 0;
    if (
      typeof value === "string" ||
      typeof value === "number" ||
      typeof value === "bigint" ||
      value instanceof Uint8Array
    ) {
      return value;
    }
    return JSON.stringify(value);
  });
}

function stripNullPrototype<T>(value: T): T {
  if (!value || typeof value !== "object" || Array.isArray(value) || value instanceof Uint8Array) {
    return value;
  }
  return { ...(value as Record<string, unknown>) } as T;
}

export interface SqliteD1Harness {
  db: D1Database;
  raw: DatabaseSyncLike;
  queries: RecordedSqlQuery[];
  businessWrites(): RecordedSqlQuery[];
  ddlQueries(): RecordedSqlQuery[];
  readQueries(): RecordedSqlQuery[];
  resetQueryLog(): void;
  exec(sql: string): void;
  close(): void;
}

const EVALUATIONS_BOOT_DDL = `
  CREATE TABLE IF NOT EXISTS evaluations (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    trace_id TEXT NOT NULL,
    span_id TEXT,
    agent_class TEXT,
    task_kind TEXT,
    evaluator_name TEXT NOT NULL,
    score REAL,
    label TEXT,
    explanation TEXT,
    action_taken TEXT,
    retry_count INTEGER DEFAULT 0,
    created_at TEXT NOT NULL
  );
  CREATE INDEX IF NOT EXISTS idx_eval_trace ON evaluations(trace_id);
  CREATE INDEX IF NOT EXISTS idx_eval_agent ON evaluations(agent_class, created_at);
  CREATE INDEX IF NOT EXISTS idx_eval_score ON evaluations(score, created_at);
`;

export function createSqliteD1(opts: { bootstrapEvaluations?: boolean } = {}): SqliteD1Harness {
  const { DatabaseSync } = loadNodeSqlite();
  const raw = new DatabaseSync(":memory:");
  raw.exec("PRAGMA foreign_keys = ON;");
  if (opts.bootstrapEvaluations !== false) {
    raw.exec(EVALUATIONS_BOOT_DDL);
  }

  const queries: RecordedSqlQuery[] = [];
  let inBatchTransaction = false;

  interface BoundStatementInternal extends D1PreparedStatement {
    __runSyncInTx: () => D1Result<unknown>;
  }

  function makeStatement(sql: string, bindings: unknown[] = []): BoundStatementInternal {
    const record = () => {
      queries.push({
        kind: classifySqlStatement(sql),
        sql,
        bindings: [...bindings],
      });
    };

    const runSync = (): D1Result<unknown> => {
      record();
      const stmt = raw.prepare(sql);
      const normalized = normalizeSqlBindings(bindings);
      const kind = classifySqlStatement(sql);
      if (kind === "read") {
        const rows = stmt.all(...normalized).map((row) => stripNullPrototype(row));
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
        } as unknown as D1Result<unknown>;
      }
      const outcome = stmt.run(...normalized);
      const changes = Number(outcome.changes);
      const lastRowId = Number(outcome.lastInsertRowid);
      return {
        results: [],
        success: true,
        meta: {
          duration: 0,
          changes,
          last_row_id: lastRowId,
          changed_db: changes > 0,
          size_after: 0,
          rows_read: 0,
          rows_written: changes,
        },
      } as unknown as D1Result<unknown>;
    };

    const stmt = {
      bind: (...args: unknown[]) => makeStatement(sql, [...bindings, ...args]),
      first: async <T = unknown>(colName?: string): Promise<T | null> => {
        record();
        const prepared = raw.prepare(sql);
        const row = prepared.get(...normalizeSqlBindings(bindings));
        if (!row) return null;
        const clean = stripNullPrototype(row);
        if (colName !== undefined) {
          return ((clean as Record<string, unknown>)[colName] as T | undefined) ?? null;
        }
        return clean as unknown as T;
      },
      all: async <T = Record<string, unknown>>(): Promise<D1Result<T>> => {
        record();
        const prepared = raw.prepare(sql);
        const rows = prepared.all(...normalizeSqlBindings(bindings)).map((row) => stripNullPrototype(row)) as unknown as T[];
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
        } as unknown as D1Result<T>;
      },
      run: async (): Promise<D1Result<unknown>> => runSync(),
      raw: async <T = unknown[]>(): Promise<T[]> => {
        record();
        const prepared = raw.prepare(sql);
        const rows = prepared.all(...normalizeSqlBindings(bindings));
        return rows.map((row) => Object.values(row)) as unknown as T[];
      },
      __runSyncInTx: runSync,
    };

    return stmt as unknown as BoundStatementInternal;
  }

  const db = {
    prepare: (sql: string) => makeStatement(sql),
    batch: async <T = unknown>(statements: D1PreparedStatement[]): Promise<D1Result<T>[]> => {
      const results: D1Result<T>[] = [];
      const manageTx = !inBatchTransaction;
      if (manageTx) {
        raw.exec("BEGIN IMMEDIATE;");
        inBatchTransaction = true;
      }
      try {
        for (const statement of statements) {
          const internal = statement as unknown as BoundStatementInternal;
          results.push(internal.__runSyncInTx() as D1Result<T>);
        }
        if (manageTx) {
          raw.exec("COMMIT;");
          inBatchTransaction = false;
        }
        return results;
      } catch (err) {
        if (manageTx) {
          try {
            raw.exec("ROLLBACK;");
          } catch {
            // ignore rollback error if SQLite already aborted the transaction
          }
          inBatchTransaction = false;
        }
        throw err;
      }
    },
    exec: async (sql: string) => {
      queries.push({ kind: classifySqlStatement(sql), sql, bindings: [] });
      raw.exec(sql);
      return { count: 1, duration: 0 };
    },
    dump: async () => new ArrayBuffer(0),
    withSession: () => db as unknown as D1DatabaseSession,
  } as unknown as D1Database;

  return {
    db,
    raw,
    queries,
    businessWrites: () => queries.filter((q) => q.kind === "business_write"),
    ddlQueries: () => queries.filter((q) => q.kind === "ddl"),
    readQueries: () => queries.filter((q) => q.kind === "read"),
    resetQueryLog: () => {
      queries.length = 0;
    },
    exec: (sql: string) => raw.exec(sql),
    close: () => raw.close(),
  };
}

export interface StoredR2Entry {
  bytes: Uint8Array;
  etag: string;
  uploaded: Date;
  httpMetadata?: R2HTTPMetadata;
  customMetadata?: Record<string, string>;
}

export interface MemoryR2Harness {
  bucket: R2Bucket;
  objects: Map<string, StoredR2Entry>;
  puts: Array<{ key: string; bytes: number; createOnly: boolean }>;
  deletes: string[];
  resetCallLog(): void;
}

async function toBytesAsync(value: unknown): Promise<Uint8Array> {
  if (value instanceof ReadableStream) {
    const reader = (value as ReadableStream<Uint8Array>).getReader();
    const chunks: Uint8Array[] = [];
    let total = 0;
    while (true) {
      const { done, value: chunk } = await reader.read();
      if (done) break;
      if (chunk) {
        chunks.push(new Uint8Array(chunk));
        total += chunk.byteLength;
      }
    }
    const merged = new Uint8Array(total);
    let offset = 0;
    for (const c of chunks) {
      merged.set(c, offset);
      offset += c.byteLength;
    }
    return merged;
  }
  if (value instanceof Uint8Array) return new Uint8Array(value);
  if (value instanceof ArrayBuffer) return new Uint8Array(value.slice(0));
  if (ArrayBuffer.isView(value)) {
    return new Uint8Array(value.buffer.slice(value.byteOffset, value.byteOffset + value.byteLength));
  }
  if (typeof value === "string") return new TextEncoder().encode(value);
  return new TextEncoder().encode(String(value ?? ""));
}

function makeChunkedStream(bytes: Uint8Array): ReadableStream<Uint8Array> {
  let cursor = 0;
  const step = 65_536;
  return new ReadableStream<Uint8Array>({
    pull(controller) {
      if (cursor >= bytes.byteLength) {
        controller.close();
        return;
      }
      const end = Math.min(bytes.byteLength, cursor + step);
      controller.enqueue(bytes.subarray(cursor, end));
      cursor = end;
    },
  });
}

async function sha256Hex(bytes: Uint8Array): Promise<string> {
  const buf = new ArrayBuffer(bytes.byteLength);
  new Uint8Array(buf).set(bytes);
  const digest = await crypto.subtle.digest("SHA-256", buf);
  return Array.from(new Uint8Array(digest))
    .map((b) => b.toString(16).padStart(2, "0"))
    .join("");
}

export function createMemoryR2(): MemoryR2Harness {
  const objects = new Map<string, StoredR2Entry>();
  const puts: Array<{ key: string; bytes: number; createOnly: boolean }> = [];
  const deletes: string[] = [];
  const multipartSessions = new Map<
    string,
    {
      key: string;
      options?: R2MultipartOptions;
      parts: Map<number, { bytes: Uint8Array; etag: string }>;
      aborted: boolean;
    }
  >();

  const makeMultipartHandle = (key: string, uploadId: string): R2MultipartUpload =>
    ({
      key,
      uploadId,
      uploadPart: async (partNumber: number, value: unknown): Promise<R2UploadedPart> => {
        const sess = multipartSessions.get(uploadId);
        if (!sess || sess.aborted || sess.key !== key) {
          throw new Error(`No active multipart upload '${uploadId}' for '${key}'`);
        }
        const bytes = await toBytesAsync(value);
        const etag = `mp-${partNumber}-${await sha256Hex(bytes)}`;
        sess.parts.set(partNumber, { bytes, etag });
        return { partNumber, etag };
      },
      abort: async (): Promise<void> => {
        const sess = multipartSessions.get(uploadId);
        if (sess) sess.aborted = true;
        multipartSessions.delete(uploadId);
      },
      complete: async (uploadedParts: R2UploadedPart[]): Promise<R2Object> => {
        const sess = multipartSessions.get(uploadId);
        if (!sess || sess.aborted || sess.key !== key) {
          throw new Error(`No active multipart upload '${uploadId}' for '${key}'`);
        }
        const ordered = [...uploadedParts].sort((a, b) => a.partNumber - b.partNumber);
        let total = 0;
        const buffers: Uint8Array[] = [];
        for (let i = 0; i < ordered.length; i += 1) {
          const item = ordered[i];
          const stored = sess.parts.get(item.partNumber);
          if (!stored || stored.etag !== item.etag) {
            throw new Error(`Multipart part ${item.partNumber} missing or etag mismatch`);
          }
          if (i + 1 < ordered.length && stored.bytes.byteLength < 5 * 1024 * 1024) {
            throw new Error(
              `R2 non-trailing multipart part ${item.partNumber} must be >= 5 MiB (got ${stored.bytes.byteLength})`,
            );
          }
          if (i > 0 && i + 1 < ordered.length && stored.bytes.byteLength !== buffers[0].byteLength) {
            throw new Error("R2 non-trailing multipart parts must have uniform byte size");
          }
          buffers.push(stored.bytes);
          total += stored.bytes.byteLength;
        }
        const merged = new Uint8Array(total);
        let offset = 0;
        for (const b of buffers) {
          merged.set(b, offset);
          offset += b.byteLength;
        }
        const etag = await sha256Hex(merged);
        const entry: StoredR2Entry = {
          bytes: merged,
          etag,
          uploaded: new Date(),
          httpMetadata: sess.options?.httpMetadata as R2HTTPMetadata | undefined,
          customMetadata: sess.options?.customMetadata,
        };
        objects.set(key, entry);
        puts.push({ key, bytes: merged.byteLength, createOnly: false });
        multipartSessions.delete(uploadId);
        return {
          key,
          version: etag,
          size: merged.byteLength,
          etag,
          httpEtag: `"${etag}"`,
          checksums: {},
          uploaded: entry.uploaded,
          httpMetadata: entry.httpMetadata,
          customMetadata: entry.customMetadata,
          storageClass: "Standard",
          writeHttpMetadata: () => undefined,
        } as unknown as R2Object;
      },
    }) as unknown as R2MultipartUpload;

  const bucket = {
    head: vi.fn(async (key: string): Promise<R2Object | null> => {
      const entry = objects.get(key);
      if (!entry) return null;
      return {
        key,
        version: entry.etag,
        size: entry.bytes.byteLength,
        etag: entry.etag,
        httpEtag: `"${entry.etag}"`,
        checksums: {},
        uploaded: entry.uploaded,
        httpMetadata: entry.httpMetadata,
        customMetadata: entry.customMetadata,
        storageClass: "Standard",
        writeHttpMetadata: () => undefined,
      } as unknown as R2Object;
    }),
    get: vi.fn(async (key: string): Promise<R2ObjectBody | null> => {
      const entry = objects.get(key);
      if (!entry) return null;
      const copy = new Uint8Array(entry.bytes);
      return {
        key,
        version: entry.etag,
        size: copy.byteLength,
        etag: entry.etag,
        httpEtag: `"${entry.etag}"`,
        checksums: {},
        uploaded: entry.uploaded,
        httpMetadata: entry.httpMetadata,
        customMetadata: entry.customMetadata,
        storageClass: "Standard",
        body: makeChunkedStream(copy),
        bodyUsed: false,
        arrayBuffer: async () => {
          const out = new ArrayBuffer(copy.byteLength);
          new Uint8Array(out).set(copy);
          return out;
        },
        bytes: async () => new Uint8Array(copy),
        text: async () => new TextDecoder().decode(copy),
        json: async <T = unknown>() => JSON.parse(new TextDecoder().decode(copy)) as T,
        blob: async () => new Blob([copy]),
        writeHttpMetadata: () => undefined,
      } as unknown as R2ObjectBody;
    }),
    put: vi.fn(async (
      key: string,
      value: unknown,
      options?: R2PutOptions,
    ): Promise<R2Object | null> => {
      const onlyIf = options?.onlyIf as R2Conditional | undefined;
      const createOnly = Boolean(onlyIf && "etagDoesNotMatch" in onlyIf && onlyIf.etagDoesNotMatch === "*");
      const bytes = value ? await toBytesAsync(value) : new Uint8Array(0);
      puts.push({ key, bytes: bytes.byteLength, createOnly });
      if (createOnly && objects.has(key)) {
        return null;
      }
      const etag = await sha256Hex(bytes);
      const entry: StoredR2Entry = {
        bytes,
        etag,
        uploaded: new Date(),
        httpMetadata: options?.httpMetadata as R2HTTPMetadata | undefined,
        customMetadata: options?.customMetadata,
      };
      objects.set(key, entry);
      return {
        key,
        version: etag,
        size: bytes.byteLength,
        etag,
        httpEtag: `"${etag}"`,
        checksums: {},
        uploaded: entry.uploaded,
        httpMetadata: entry.httpMetadata,
        customMetadata: entry.customMetadata,
        storageClass: "Standard",
        writeHttpMetadata: () => undefined,
      } as unknown as R2Object;
    }),
    delete: vi.fn(async (keys: string | string[]) => {
      const list = Array.isArray(keys) ? keys : [keys];
      for (const key of list) {
        deletes.push(key);
        objects.delete(key);
      }
    }),
    list: vi.fn(async (options?: R2ListOptions): Promise<R2Objects> => {
      const prefix = options?.prefix ?? "";
      const matched = Array.from(objects.entries())
        .filter(([key]) => key.startsWith(prefix))
        .map(([key, entry]) => ({
          key,
          version: entry.etag,
          size: entry.bytes.byteLength,
          etag: entry.etag,
          httpEtag: `"${entry.etag}"`,
          checksums: {},
          uploaded: entry.uploaded,
          httpMetadata: entry.httpMetadata,
          customMetadata: entry.customMetadata,
          storageClass: "Standard",
          writeHttpMetadata: () => undefined,
        })) as unknown as R2Object[];
      return {
        objects: matched,
        truncated: false,
        delimitedPrefixes: [],
      } as unknown as R2Objects;
    }),
    createMultipartUpload: vi.fn(
      async (key: string, options?: R2MultipartOptions): Promise<R2MultipartUpload> => {
        const uploadId = `upload-${crypto.randomUUID()}`;
        multipartSessions.set(uploadId, {
          key,
          options,
          parts: new Map(),
          aborted: false,
        });
        return makeMultipartHandle(key, uploadId);
      },
    ),
    resumeMultipartUpload: vi.fn((key: string, uploadId: string): R2MultipartUpload => {
      return makeMultipartHandle(key, uploadId);
    }),
  } as unknown as R2Bucket;

  return {
    bucket,
    objects,
    puts,
    deletes,
    resetCallLog: () => {
      puts.length = 0;
      deletes.length = 0;
    },
  };
}
