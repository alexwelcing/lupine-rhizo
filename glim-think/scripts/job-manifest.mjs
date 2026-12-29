// An operator-only client. Never take a URL, cursor or credential from a file.
// The only network operation is a bounded GET of the private status route.
import { createHash, createHmac, timingSafeEqual } from "node:crypto";
import { constants, existsSync } from "node:fs";
import { lstat, open, readdir, realpath } from "node:fs/promises";
import { basename, dirname, join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const pageBytes = 64 * 1024, maxPages = 128, perCall = 4;
const hash = text => createHash("sha256").update(text).digest("hex");
const requireState = ok => { if (!ok) throw Error("Unverified manifest or unsafe configuration"); };
const kinds = ["round", "literature", "evaluate", "broadcast", "claim-image", "claim-audio",
  "manifold_analysis", "causal_screen", "causal_structure_property", "causal_structure_scalefree",
  "causal_data_integrity", "data_purge", "corpus_audit", "multiproperty_seed", "model_geometry_distill", "mlip_cell_run"];
function scope(kind, outcome) {
  requireState((kind === null || kinds.includes(kind)) &&
    (outcome === null || ["pending", "success", "failed", "duplicate"].includes(outcome)));
  return { kind, outcome };
}

function validate(entry, prior, source, token, seen) {
  const { page, sha256, readAt, mac, nextCursor } = entry;
  requireState(JSON.stringify(entry) === JSON.stringify({ page, sha256, readAt, mac, nextCursor }) &&
    JSON.stringify(entry).length <= pageBytes && new Date(readAt).toISOString() === readAt &&
    Object.entries(source).every(([k, v]) => page[k] === v) && hash(JSON.stringify(page)) === sha256);
  const { after, through, ceiling, jobs } = page;
  const prefix = ["m1", ceiling, through, sha256, Date.parse(readAt)].join(".");
  const expected = createHmac("sha256", token).update(JSON.stringify([source, prefix])).digest();
  requireState(/^[0-9a-f]{64}$/.test(mac) && timingSafeEqual(expected, Buffer.from(mac, "hex")));
  requireState([after, through, ceiling].every(Number.isSafeInteger) &&
    after === (prior?.page.through ?? 0) && page.previous === (prior?.sha256 ?? null) &&
    (!prior || (prior.nextCursor && prior.page.ceiling === ceiling)) &&
    (through > after || (!prior && through === 0 && ceiling === 0)) && through <= ceiling && through - after <= 128 &&
    page.scan === (through < ceiling ? "partial" : "at_ceiling") &&
    nextCursor === (through < ceiling ? prefix + "." + mac : null) && Array.isArray(jobs) && jobs.length <= 8);
  let last = after;
  for (const row of jobs) {
    requireState(Number.isSafeInteger(row.ref) && row.ref > last && row.ref <= through &&
      (!source.kind || source.kind === row.kind) && (!source.outcome || source.outcome === row.outcome));
    last = row.ref;
    if (row.jobIdSha256 !== null) {
      requireState(/^[0-9a-f]{64}$/.test(row.jobIdSha256) && !seen.has(row.jobIdSha256));
      seen.add(row.jobIdSha256);
    }
  }
}

// These files belong in an operator-owned private directory outside Git.
// Only new files. Refuse aliasing via symlinks, hard links or special files.
async function location(file) {
  requireState(process.getuid && resolve(file) === file && file.endsWith(".json"));
  const dir = dirname(file), stat = await lstat(dir);
  requireState(stat.isDirectory() && stat.uid === process.getuid() && !(stat.mode & 0o077) && await realpath(dir) === dir);
  for (let d = dir; ; d = dirname(d)) {
    // Some sandboxes reserve an empty .git directory at a mount root.
    const marker = join(d, ".git");
    requireState(basename(d) !== ".git");
    if (existsSync(marker)) requireState((await lstat(marker)).isDirectory() && !(await readdir(marker)).length);
    if (d === dirname(d)) break;
  }
}

async function load(file, originSha256, token) {
  await location(file);
  const handle = await open(file, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK);
  try {
    const stat = await handle.stat();
    requireState(stat.isFile() && stat.uid === process.getuid() && !(stat.mode & 0o077) && stat.nlink === 1 &&
      stat.size <= maxPages * pageBytes);
    const raw = await handle.readFile("utf8");
    const pages = JSON.parse(raw);
    requireState(Array.isArray(pages) && pages.length && pages.length <= maxPages && JSON.stringify(pages) + "\n" === raw);
    const first = pages[0].page;
    const source = { format: "rhizo-job-manifest-v1", originSha256, revision: first.revision, ...scope(first.kind, first.outcome) };
    const seen = new Set();
    pages.forEach((p, i) => validate(p, pages[i - 1], source, token, seen));
    return { pages, source, seen };
  } finally { await handle.close(); }
}

async function receive(response, revision) {
  requireState(response.status === 200 && !response.redirected &&
    response.headers.get("X-Rhizo-Job-Manifest") === "1" && response.headers.get("X-Rhizo-Revision") === revision &&
    response.headers.get("cache-control")?.includes("no-store"));
  const chunks = [];
  let n = 0;
  for await (const chunk of response.body) {
    requireState((n += chunk.length) <= pageBytes);
    chunks.push(chunk);
  }
  const text = Buffer.concat(chunks).toString("utf8");
  const entry = JSON.parse(text);
  requireState(JSON.stringify(entry) === text);
  return entry;
}

function summary(pages) {
  const rows = pages.flatMap(p => p.page.jobs);
  const keys = rows.map(r => r.keySha256).filter(Boolean);
  const end = pages.at(-1);
  const phases = { reservation_only: 0, started_pending: 0, success_recorded: 0, failure_recorded: 0,
    failure_without_start: 0, duplicate_recorded: 0, inconsistent: 0 };
  const successScope = { handler: 0, fanout: 0, dispatch: 0, unknown: 0 };
  for (const row of rows) {
    phases[Object.hasOwn(phases, row.phase) ? row.phase : "inconsistent"]++;
    if (row.phase === "success_recorded") {
      const scope = kinds.includes(row.kind) ? row.completionScope : "unknown";
      successScope[Object.hasOwn(successScope, scope) ? scope : "unknown"]++;
    }
  }
  return { pages: pages.length, rows: rows.length, scan: end.page.scan, sha256: end.sha256,
    phases, successScope,
    repeatedKeyRows: keys.length - new Set(keys).size, unmatchedIds: rows.filter(r => !r.jobIdSha256).length,
    uncertainIntents: rows.filter(r => r.envelope !== "matches").length,
    canResume: Boolean(end.nextCursor) && pages.length < maxPages };
}

// Two bounded observations in caller-supplied order, never a queue history.
// Keep every left pending row in the denominator, even without a usable ID.
function pendingComparison(pages, right) {
  const counts = { reservationOnly: 0, startedPending: 0, successRecorded: 0, failedWithoutStart: 0,
    failedAfterStart: 0, duplicateRecorded: 0, ambiguous: 0, absentFromRight: 0 };
  const bucket = new Map([
    ["reservation_only", "reservationOnly"], ["started_pending", "startedPending"],
    ["success_recorded", "successRecorded"], ["failure_without_start", "failedWithoutStart"],
    ["failure_recorded", "failedAfterStart"], ["duplicate_recorded", "duplicateRecorded"],
  ]);
  for (const { page } of pages) for (const row of page.jobs) {
    if (row.outcome !== "pending") continue;
    const other = right.get(row.jobIdSha256);
    if (!row.jobIdSha256 || !row.intentSha256 || !row.keySha256 || row.envelope !== "matches" ||
        !["reservation_only", "started_pending"].includes(row.phase)) counts.ambiguous++;
    else if (!other) counts.absentFromRight++;
    else if (other.envelope !== "matches" || row.kind !== other.kind || row.enqueued !== other.enqueued ||
        row.keySha256 !== other.keySha256 || row.intentSha256 !== other.intentSha256 ||
        row.attempts > other.attempts || (row.started && row.started !== other.started)) counts.ambiguous++;
    else counts[bucket.get(other.phase) ?? "ambiguous"]++;
  }
  return counts;
}

function compare(a, b) {
  requireState(a.source.kind === b.source.kind && a.source.outcome === b.source.outcome);
  const index = pages => new Map(pages.flatMap(p => p.page.jobs).filter(j => j.jobIdSha256).map(j => [j.jobIdSha256, j]));
  const left = index(a.pages), right = index(b.pages);
  const matched = [...left.keys()].filter(k => right.has(k));
  const changed = fn => matched.filter(k => JSON.stringify(fn(left.get(k))) !== JSON.stringify(fn(right.get(k)))).length;
  return { before: summary(a.pages), after: summary(b.pages), sameRevision: a.source.revision === b.source.revision,
    matched: matched.length, onlyBefore: left.size - matched.length, onlyAfter: right.size - matched.length,
    changedRows: changed(j => j), changedIntent: changed(j => [j.keySha256, j.intentSha256, j.envelope]),
    pendingAtLeft: pendingComparison(a.pages, right), pendingCause: "unknown", delivery: "unknown",
    changedReceipt: changed(j => [j.kind, j.enqueued, j.attempts, j.phase, j.outcome, j.started, j.finished]),
    changedEvidence: changed(j => j.evidence), changedDedup: changed(j => j.dedup) };
}

export async function manifest(args, env = process.env, send = fetch) {
  const [action, first, second, last] = args;
  const { WORKER_URL: origin, GLIM_REVISION: revision } = env;
  const token = env.INTERNAL_TASK_TOKEN?.trim();
  requireState(token && origin?.startsWith("https://") && new URL(origin).origin === origin);
  const originSha256 = hash(origin);
  if (action === "compare" && args.length === 3)
    return compare(await load(first, originSha256, token), await load(second, originSha256, token));
  const resume = action === "resume";
  requireState(/^[a-f0-9]{40}$/.test(revision) && (resume ? args.length === 3 :
    action === "export" && (args.length === 2 || args.length === 4)));
  const output = resume ? second : first;
  await location(output);
  requireState(!existsSync(output));
  const filter = v => v === undefined || v === "all" ? null : v;
  const { pages, source, seen } = resume ? await load(first, originSha256, token) :
    { pages: [], seen: new Set(), source: { format: "rhizo-job-manifest-v1", originSha256, revision,
      ...scope(filter(second), filter(last)) } };
  requireState(source.revision === revision && (!resume || summary(pages).canResume));
  const url = new URL("/admin/research/job-status", origin);
  if (source.kind) url.searchParams.set("kind", source.kind);
  if (source.outcome) url.searchParams.set("outcome", source.outcome);
  for (let i = 0; i < perCall && pages.length < maxPages; i++) {
    const prior = pages.at(-1);
    const headers = { "X-Internal-Token": token, "X-Rhizo-Job-Manifest": "1" };
    if (prior) headers["X-Rhizo-Job-After"] = prior.nextCursor;
    const entry = await receive(await send(url.href, {
      method: "GET", redirect: "error", headers, signal: AbortSignal.timeout(15000),
    }), revision);
    validate(entry, prior, source, token, seen);
    pages.push(entry);
    if (!entry.nextCursor) break;
  }
  const bytes = JSON.stringify(pages) + "\n";
  requireState(Buffer.byteLength(bytes) <= maxPages * pageBytes);
  const handle = await open(output, "wx", 0o600);
  try { await handle.writeFile(bytes); await handle.sync(); } finally { await handle.close(); }
  return summary(pages);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  manifest(process.argv.slice(2)).then(result => console.log(JSON.stringify(result))).catch(() => {
    console.error("Export or comparison unconfirmed. Check private paths, service configuration, revision and file integrity.");
    process.exitCode = 1;
  });
}
