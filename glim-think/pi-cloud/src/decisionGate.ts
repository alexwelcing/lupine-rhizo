import type { Review } from "./agentNotebook";

// Each review has one immutable prerequisite. Walk from the decision toward
// its evidence, never outward across all dependents or through a revisits link.
export const limit = 12;
const windowMs = 15_000;
// A newer or unreproducible evaluator attempt need not correspond to a
// replacement public archive. Never manufacture a supersession edge for it.
export class StaleAttempt extends Error {}
type Issue = {
  status: "blocked";
  reason: "pending" | "disputed" | "superseded" | "stale_attempt";
  affected: string;
} | {
  status: "unknown";
  reason: "cycle" | "limit" | "missing" | "invalid" | "unavailable" | "changed" | "timeout";
  affected: string;
};
type Path = { rows: Review[]; issue?: Issue };
type Load = (work: string) => Review | undefined;

export function prerequisites(root: Review, load: Load): Path {
  return lineage(root, load, limit, row => readiness(root, row));
}

export function readiness(root: Review, row: Review): Issue | undefined {
  if (row.dispute) return { status: "blocked", reason: "disputed", affected: row.work };
  if (row !== root && row.state !== "reviewed")
    return { status: "blocked", reason: "pending", affected: row.work };
}

// A queue scan follows the same edges past a pending or disputed review.
// Only prerequisites() applies the decision policy and its fixed bound.
export function lineage(root: Review, load: Load, maxRows: number, stop?: (row: Review) => Issue | undefined): Path {
  const rows: Review[] = [];
  const seen = new Set<string>();
  let id: string | undefined = root.work;
  while (id !== undefined) {
    if (!/^[a-f0-9]{64}$/.test(id))
      return { rows, issue: { status: "unknown", reason: "invalid", affected: root.work } };
    if (seen.has(id)) return { rows, issue: { status: "unknown", reason: "cycle", affected: id } };
    if (rows.length === maxRows) return { rows, issue: { status: "unknown", reason: "limit", affected: id } };
    const row: Review | undefined = rows.length ? load(id) : root;
    if (!row) return { rows, issue: { status: "unknown", reason: "missing", affected: id } };
    if (row.work !== id || !Number.isSafeInteger(row.version) || row.version < 1 ||
        (row.source?.kind !== "activity" && row.source?.kind !== "elastic") ||
        (row.state === "reviewed" && row.outcome?.kind !==
          (row.source.kind === "activity" ? "agent_review" : "record_arithmetic")))
      return { rows, issue: { status: "unknown", reason: "invalid", affected: id } };
    seen.add(id);
    rows.push(row);
    const issue = stop?.(row);
    if (issue) return { rows, issue };
    id = row.dependsOn;
  }
  return { rows };
}

// Pi and Glim have no shared transaction. A second observation can catch a
// correction published during the walk. It cannot prevent a later publication.
// Return a synchronous check to run with the actual SQLite mutation. Never
// accept a cached decision, caller-supplied proof or earlier page as authority.
export async function observe(path: Path, current: (row: Review) => Promise<boolean>, decision: boolean) {
  const start = Date.now();
  let issue = path.issue;
  const timeout: Issue = { status: "unknown", reason: "timeout", affected: path.rows[0]?.work };
  for (let pass = 0; !issue && pass < (decision ? 2 : 1); pass++) {
    for (const row of path.rows) {
      if (row.source.kind !== "activity") continue; // Frozen arithmetic has no activity head.
      if (Date.now() - start >= windowMs) { issue = timeout; break; }
      try {
        if (await current(row)) continue;
        issue = { status: "blocked", reason: "superseded", affected: row.work };
      } catch (err) {
        issue = err instanceof StaleAttempt ? { status: "blocked", reason: "stale_attempt", affected: row.work } :
          { status: "unknown", reason: "unavailable", affected: row.work };
      }
      break;
    }
  }
  return (now: Path): Issue | undefined => {
    if (now.issue) return now.issue;
    if (issue) return issue;
    if (Date.now() - start >= windowMs) return timeout;
    for (const [index, prior] of path.rows.entries()) {
      const row = now.rows[index];
      if (prior.work !== row?.work || prior.version !== row.version || prior.dependsOn !== row.dependsOn)
        return { status: "unknown", reason: "changed", affected: prior.work };
    }
  };
}
