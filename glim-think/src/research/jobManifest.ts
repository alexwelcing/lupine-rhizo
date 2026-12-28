// Only the private job-status handler uses this format. A digest compares
// observations. The service MAC binds the inspection time and continuation
// separately so unchanged observations hash identically on a later read.
import { timingSafeEqual } from "../middleware/access";

const encode = (value: string) => new TextEncoder().encode(value);
const hex = (b: ArrayBuffer) => Array.from(new Uint8Array(b), v => v.toString(16).padStart(2, "0")).join("");

export async function fingerprint(text: string | null) {
  return text ? hex(await crypto.subtle.digest("SHA-256", encode(text))) : null;
}

type Stored = {
  job_id: string | null; dedup_key: string | null; enqueued_at: string; stored?: string | null;
};

// A key can contain an entire literature query. Never return it verbatim.
// Hash the actual JSON bytes, including enqueue time, before any interpretation.
export async function identity(row: Stored, kind: string) {
  const id = row.job_id;
  const jobId = id && kind !== "unknown" && id.startsWith("job-" + kind + "-") &&
    /^\d{13}-[a-z0-9]{1,6}$/.test(id.slice(kind.length + 5)) ? id : null;
  const raw = row.stored ?? null;
  let envelope = raw === null ? "unavailable" : "unverified";
  if (raw && row.dedup_key && kind !== "unknown") {
    try {
      const task = JSON.parse(raw);
      // The producer stores JSON.stringify(task). Duplicate names, a
      // mismatched envelope or legacy formatting cannot prove that binding.
      if (task?.kind === kind && task.dedup_key === row.dedup_key &&
          task.enqueued_at === row.enqueued_at && JSON.stringify(task) === raw) envelope = "matches";
    } catch { /* A malformed intent still has a byte fingerprint. */ }
  }
  return { jobId, keySha256: await fingerprint(row.dedup_key), intentSha256: await fingerprint(raw), envelope };
}

type Scope = { kind: string | null; outcome: string | null };
type Position = { cap?: number; after: number; previous?: string };
type Page = { jobs: unknown[]; through: number; ceiling: number; rollout: object };

export async function inspection(token: string, origin: string, revision: string, { kind, outcome }: Scope) {
  const source = { format: "rhizo-job-manifest-v1", originSha256: await fingerprint(origin), revision, kind, outcome };
  const key = await crypto.subtle.importKey("raw", encode(token), { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
  const sign = async (prefix: string) =>
    hex(await crypto.subtle.sign("HMAC", key, encode(JSON.stringify([source, prefix]))));

  async function resume(cursor: string | null): Promise<Position | null> {
    if (cursor === null) return { after: 0 };
    const match = /^m1\.([1-9]\d{0,15})\.([1-9]\d{0,15})\.([a-f0-9]{64})\.([1-9]\d{12})\.([a-f0-9]{64})$/.exec(cursor);
    if (!match) return null;
    const cap = Number(match[1]), after = Number(match[2]);
    if (!Number.isSafeInteger(cap) || after >= cap ||
        !timingSafeEqual(match[5], await sign(cursor.slice(0, -65)))) return null;
    return { cap, after, previous: match[3] };
  }

  async function seal(position: Position, readAt: string, data: Page) {
    const { through, ceiling } = data;
    const page = { ...source, after: position.after, previous: position.previous ?? null, ...data,
      scan: through < ceiling ? "partial" : "at_ceiling", consistency: "non_atomic",
      pendingCause: "unknown", executingRevision: "unknown", delivery: "unknown", scientificValidity: "unassessed" };
    const sha256 = await fingerprint(JSON.stringify(page));
    const prefix = `m1.${ceiling}.${through}.${sha256}.${Date.parse(readAt)}`;
    const mac = await sign(prefix);
    return { page, sha256, readAt, mac, nextCursor: through < ceiling ? prefix + "." + mac : null };
  }

  return { resume, seal };
}
