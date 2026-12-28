import type { Review } from "./agentNotebook";

// Each review has one immutable prerequisite. Walk from the decision toward
// its evidence, never outward across all dependents or through a revisits link.
const limit = 12;
const windowMs = 15_000;
type Issue = {
  status: "blocked";
  reason: "pending" | "disputed" | "superseded";
  affected: string;
} | {
  status: "unknown";
  reason: "cycle" | "limit" | "missing" | "invalid" | "unavailable" | "changed" | "timeout";
  affected: string;
};
type Path = { rows: Review[]; issue?: Issue };
type Load = (work: string) => Review | undefined;

export function prerequisites(root: Review, load: Load): Path {
  const rows: Review[] = [];
  const seen = new Set<string>();
  let id: string | undefined = root.work;
  while (id !== undefined) {
    if (!/^[a-f0-9]{64}$/.test(id))
      return { rows, issue: { status: "unknown", reason: "invalid", affected: root.work } };
    if (seen.has(id)) return { rows, issue: { status: "unknown", reason: "cycle", affected: id } };
    if (rows.length === limit) return { rows, issue: { status: "unknown", reason: "limit", affected: id } };
    const row: Review | undefined = rows.length ? load(id) : root;
    if (!row) return { rows, issue: { status: "unknown", reason: "missing", affected: id } };
    if (row.work !== id || !Number.isSafeInteger(row.version) || row.version < 1 ||
        (row.source?.kind !== "activity" && row.source?.kind !== "elastic") ||
        (row.state === "reviewed" && row.outcome?.kind !==
          (row.source.kind === "activity" ? "agent_review" : "record_arithmetic")))
      return { rows, issue: { status: "unknown", reason: "invalid", affected: id } };
    seen.add(id);
    rows.push(row);
    if (row.dispute) return { rows, issue: { status: "blocked", reason: "disputed", affected: id } };
    if (row !== root && row.state !== "reviewed")
      return { rows, issue: { status: "blocked", reason: "pending", affected: id } };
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
      } catch {
        issue = { status: "unknown", reason: "unavailable", affected: row.work };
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
