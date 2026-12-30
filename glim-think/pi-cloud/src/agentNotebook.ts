// Private service binding only. The caller has one deployment-assigned agent
// identity. Its team has a separate Pi object, never an operator's subject.
import { WorkerEntrypoint } from "cloudflare:workers";
import { z } from "zod";
import { elasticSource, evidenceEndpoint, evidenceQuery, hasReviewGrant, sourcePage, sourceQuery } from "../../src/workspace/reviewSources";
import { isPublicText, publicActivityIdSchema, publicActivitySha256 as sha256 } from "../../src/workspace/researchActivityContracts";
import { matchRow } from "./benchmark";
import { alloy } from "./alloy";
import { panelArchive, panelId, panelQuery } from "../../src/workspace/panelReview";
import { panelPlan } from "./panelPlan";
import { deny, json, readBounded, type Settings } from "./common";
import { notebookEndpoint } from "./agentClient";
import { observe, prerequisites, StaleAttempt } from "./decisionGate";
import { affectedWork } from "./affectedWork";
import { acknowledgement, citations, impactCursor, leaseMs, taskChange, text } from "./impactContracts";
import { readTasks, prepareTask } from "./reconsideration";

const alias = z.string().regex(/^[a-z][a-z0-9-]{0,39}$/);
const grant = z.strictObject({ team: alias, agent: alias });
const digest = z.string().regex(/^[0-9a-f]{64}$/);
const membership = z.strictObject({
  team: alias, agents: z.array(z.strictObject({ agent: alias, sha256: digest })).min(1).max(32),
}).refine(({ agents }) => new Set(agents.map(a => a.agent)).size === agents.length &&
  new Set(agents.map(a => a.sha256)).size === agents.length);
export type Agent = z.infer<typeof grant>;
const teamName = (team: string) => "agent-notebook:v1:" + team;

async function authorize(env: Settings, selector: unknown, request: Request) {
  if (!env.AGENT_NOTEBOOK || !(request instanceof Request) || request.url !== notebookEndpoint) return;
  const caller = grant.safeParse(selector);
  if (!caller.success) return;
  const policy = membership.safeParse(JSON.parse(env.AGENT_NOTEBOOK));
  if (!policy.success || caller.data.team !== policy.data.team) return;
  const agents = new Map(policy.data.agents.map(a => ["agent:" + a.agent, a.sha256]));
  const actor = "agent:" + caller.data.agent;
  const authority = agents.get(actor);
  if (!authority || !await hasReviewGrant(request, authority)) return;
  return { caller: caller.data, actor, authority, agents };
}
export type Access = NonNullable<Awaited<ReturnType<typeof authorize>>>;
const activityPlan = z.strictObject({ kind: z.literal("activity"), hypothesis: text, falsifier: text, cites: citations });
const plan = z.discriminatedUnion("kind", [
  z.strictObject({ kind: z.literal("elastic"), maxErrorGPa: z.number().positive().max(1500) }),
  activityPlan,
]);
const match = z.union([
  z.strictObject({ mine: z.literal(true) }),
  z.strictObject({ work: digest }),
  z.strictObject({ evidence: z.string().regex(/^[A-Za-z0-9_.:-]{1,167}$/).refine(isPublicText) }),
  z.strictObject({ activityId: publicActivityIdSchema }),
  z.strictObject({ concept: z.string().regex(/^(records|agenda)\/[A-Za-z0-9_.:-]{1,160}$/).refine(isPublicText) }),
]);
const reference = z.strictObject({ work: digest, version: z.int().positive() });
const write = { requestId: z.uuidv4(), work: digest };
const update = { ...write, version: z.int().positive() };
const correction = { archiveSha256: digest.optional() };
const owned = { ...update, ...correction, claimId: z.uuidv4() };
const lookup = z.union([sourceQuery, panelQuery]);
const commands = z.discriminatedUnion("action", [
  z.strictObject({ action: z.literal("discover"), query: lookup }),
  z.strictObject({ action: z.literal("list"), after: digest.optional() }),
  z.strictObject({ action: z.literal("related"), match, after: digest.optional() }),
  z.strictObject({ action: z.literal("read"), work: digest, after: z.int().nonnegative().optional() }),
  z.strictObject({ action: z.literal("brief"), work: digest, comparison: z.literal(true).optional() }),
  z.strictObject({ action: z.literal("sensitivity"), ...update, line: z.int().positive(), comparisonSha256: digest }),
  z.strictObject({ action: z.literal("updates"), work: digest }),
  z.strictObject({ action: z.literal("assess"), work: digest }),
  z.strictObject({ action: z.literal("affected"), cursor: impactCursor.optional() }),
  z.strictObject({ action: z.literal("acknowledge"), ...acknowledgement.shape }),
  z.strictObject({ action: z.literal("tasks"), after: digest.optional() }),
  z.strictObject({ action: z.literal("task"), work: digest, after: z.int().nonnegative().optional() }),
  z.strictObject({ action: z.literal("reconsider"), ...write, change: taskChange }),
  z.strictObject({ action: z.literal("propose"), ...write, ...correction, query: lookup, plan, dependsOn: digest.optional() }),
  z.strictObject({ action: z.literal("revisit"), ...write, ...correction, revisits: reference, plan: activityPlan }),
  z.strictObject({ action: z.literal("claim"), ...update, ...correction }),
  z.strictObject({ action: z.literal("message"), ...update, text, cites: citations.optional() }),
  z.strictObject({ action: z.enum(["progress", "handoff", "block"]), ...owned, text, cites: citations.optional() }),
  z.strictObject({ action: z.literal("finish"), ...owned,
    review: z.strictObject({ finding: text, cites: citations }).optional() }),
  z.strictObject({ action: z.literal("disagree"), ...update, archiveSha256: digest,
    finishVersion: z.int().positive(), finding: text, cites: citations }),
]);
export type Command = z.infer<typeof commands>;
type Mutation = Extract<Command, { requestId: string }>;
type Query = z.infer<typeof evidenceQuery>;

async function discover(env: Settings, query: Query) {
  if (!env.AGENDA_EVIDENCE || !digest.safeParse(env.AGENDA_EVIDENCE_GRANT).success) throw Error();
  const response = await env.AGENDA_EVIDENCE.fetch(evidenceEndpoint, {
    method: "POST", headers: { "Content-Type": "application/json", Authorization: "Bearer " + env.AGENDA_EVIDENCE_GRANT },
    body: JSON.stringify(query), redirect: "manual",
  });
  if (!response.ok) throw Error();
  const page = sourcePage.parse(await response.json());
  if (query.kind === "panel" && (page.kind !== "activity" || page.items.length > 1)) throw Error();
  const items = page.kind === "elastic" ? page.items.map(elasticSource) :
    await Promise.all(page.items.filter(a => query.kind === "head" || query.kind === "panel" || a.sources.length > 0).map(async activity => ({
      kind: "activity" as const, activity, archiveSha256: await sha256(JSON.stringify(activity)),
      // Scope private work to one attempt. A reviewed correction keeps its
      // own ordinary source identity and never inherits this trigger.
      ...(query.kind === "panel" && panelArchive(activity) && page.panelSnapshot &&
        { attemptSha256: query.attemptSha256, panelSnapshot: page.panelSnapshot }),
    })));
  return Promise.all(items.map(async source => {
    if (source.kind === "elastic" ?
        query.kind !== "elastic" || source.element !== query.element || (query.recordId && source.recordId !== query.recordId) :
        query.kind === "panel" ? !source.attemptSha256 &&
          (!source.activity.supersedes || source.activity.activityId !== "elastic-cohort-01") :
        query.kind !== "head" && (query.kind !== "activity" || (query.id && source.activity.id !== query.id))) throw Error();
    return { work: await sha256(JSON.stringify(source)), source };
  }));
}

type Snapshot = Awaited<ReturnType<typeof discover>>[number];
export type Review = Snapshot & {
  proposedBy: string;
  plan: z.infer<typeof plan>;
  dependsOn?: string;
  revisits?: z.infer<typeof reference>;
  version: number;
  state: "proposed" | "claimed" | "blocked" | "available" | "reviewed";
  dispute?: { finishVersion: number; count: number };
  sensitivity?: { finishVersion: number; actor: string; line: number; comparisonSha256: string };
  lease?: { owner: string; claimId: string; until: number; authority?: string };
  outcome?: { kind: "agent_review"; finding: string; cites: number[] } |
    { kind: "record_arithmetic"; absoluteErrorGPa: number; withinProposedLimit: boolean };
};
type Receipt = { fingerprint: string; work: string; version: number };
const reviewKey = (id: string) => "review:" + id;
const eventKey = (id: string, version: number) => "event:" + id + ":" + String(version).padStart(16, "0");
// Private like lease.authority. Keep it out of source, event and read projections.
const authorKey = (work: string, role: "propose" | "finish") => "panel-author:" + work + ":" + role;
const conflict = (error: string) => json({ error }, 409);
const pageSize = 12;

function validLease(row: Review, access: Access) {
  const lease = row.lease;
  if (lease?.authority && access.agents.get(lease.owner) === lease.authority)
    return { owner: lease.owner, claimId: lease.claimId, until: lease.until };
}

function path(storage: DurableObjectStorage, review: Review) {
  return prerequisites(review, work => storage.kv.get<Review>(reviewKey(work)));
}

function summary(storage: DurableObjectStorage, review: Review, now: number, access: Access) {
  const { work, version, source, dependsOn, proposedBy, state } = review;
  const lease = validLease(review, access);
  // List and related are local hints. A decision always checks Glim separately.
  const waiting = !!dependsOn && !!path(storage, review).issue;
  const expired = !!lease && lease.until <= now;
  return {
    work, version, proposedBy, state, dependsOn, waiting, dispute: review.dispute,
    owner: lease?.owner, revoked: !!review.lease && !lease,
    mine: !!lease && !expired && lease.owner === access.actor,
    until: lease?.until, expired, claimable: !waiting && state !== "reviewed" && (!lease || expired),
    subject: source.kind === "elastic" ? [source.element, source.property, source.potential].join(" ") : source.activity.title,
    kind: source.kind, evidence: source.kind === "elastic" ? source.evidenceId : source.activity.id,
  };
}

// A title, study ID or matching link alone cannot identify the reviewed bytes.
function replayMatch(row: Snapshot) {
  const { work, source } = row;
  return source.kind === "activity" && work === alloy.record.work &&
    source.archiveSha256 === alloy.record.archiveSha256 &&
    JSON.stringify(source.activity) === JSON.stringify(alloy.record.activity);
}

function panelMatch({ source }: Snapshot) {
  return source.kind === "activity" && !!source.attemptSha256 && !!source.panelSnapshot && panelArchive(source.activity);
}

// Only reviewed public data may cross into a separate Pi/Roam context. Never
// interpolate an agent message, identity, task payload or private ledger value.
async function brief(row: Review, comparison = false) {
  const { source } = row;
  if (source.kind === "activity") {
    if (!comparison) return json({ publicActivity: source.activity });
    if (!replayMatch(row)) return deny(400);
    return json({ publicComparison: alloy.record, publicBenchmark: alloy.evidence,
      comparisonSha256: await sha256(JSON.stringify(alloy.record)) });
  }
  const pinned = matchRow(source);
  if (!pinned) return deny(404);
  const { evidence, record } = pinned.item;
  return comparison ? json({ publicComparison: record, line: pinned.line,
    comparisonSha256: await sha256(JSON.stringify(record)) }) : json({ publicBenchmark: evidence });
}

// One hop over the same immutable links as read(). Scan a bounded page so
// existing notebooks need no index migration. Never project private text.
function related(storage: DurableObjectStorage, row: Review, query: z.infer<typeof match>, now: number, access: Access) {
  const { work, version, source, state, dependsOn, revisits } = row;
  const evidence = source.kind === "elastic" ? source.evidenceId : source.activity.id;
  if ("work" in query && dependsOn !== query.work && revisits?.work !== query.work) return [];
  if ("evidence" in query && evidence !== query.evidence) return [];
  if ("activityId" in query && (source.kind !== "activity" || source.activity.activityId !== query.activityId)) return [];
  if ("concept" in query && (source.kind !== "elastic" ||
      (source.concept !== query.concept && source.agendaConcept !== query.concept))) return [];
  const { waiting, claimable, mine } = summary(storage, row, now, access);
  if ("mine" in query && !mine) return [];
  const links = source.kind === "elastic" ? { concept: source.concept, agendaConcept: source.agendaConcept } :
    { activityId: source.activity.activityId, ...(source.attemptSha256 && { panel: true }) };
  return [{ work, version, evidence, kind: source.kind, state, dependsOn, revisits, waiting, claimable,
    dispute: row.dispute, ...links }];
}

function read(storage: DurableObjectStorage, cmd: Extract<Command, { action: "list" | "related" | "read" | "brief" }>, access: Access) {
  const now = Date.now();
  if (cmd.action === "list" || cmd.action === "related") {
    const rows = [...storage.kv.list<Review>({ prefix: "review:", limit: pageSize + 1,
      ...(cmd.after && { startAfter: reviewKey(cmd.after) }) })];
    const scanned = rows.slice(0, pageSize);
    const items = cmd.action === "related" ? scanned.flatMap(([, row]) => related(storage, row, cmd.match, now, access)) :
      scanned.map(([, row]) => summary(storage, row, now, access));
    return json({ items, next: rows.length > pageSize ? scanned.at(-1)![1].work : null });
  }
  const row = storage.kv.get<Review>(reviewKey(cmd.work));
  if (!row) return deny(404);
  if (cmd.action === "brief") return brief(row, cmd.comparison);
  const after = cmd.after ?? 0;
  if (after > row.version) return deny(400);
  const panel = panelMatch(row);
  const events = [...storage.kv.list<Record<string, unknown>>({ prefix: "event:" + cmd.work + ":",
    startAfter: eventKey(cmd.work, after), limit: pageSize })].map(([, event]) => {
      if (!panel) return event;
      // A claim's request ID doubles as its private lease ID. Teammates
      // need the event and its author, never another caller's retry keys.
      const { requestId, claimId, ...history } = event;
      return history;
    });
  const last = after + events.length;
  const state = summary(storage, row, now, access);
  return json({ ...row, lease: !panel || state.mine ? validLease(row, access) : undefined, ...state,
    events, next: last < row.version ? last : null });
}

function cited(row: Snapshot, indices: number[]) {
  const { source } = row;
  return source.kind === "activity" && indices.every(index => index < source.activity.sources.length);
}

// Read the original finish event inside the write transaction, including for
// older reviews. A counter-review neither takes a lease nor replaces a finding.
function disagree(storage: DurableObjectStorage, row: Review,
    cmd: Extract<Mutation, { action: "disagree" }>, actor: string) {
  if (row.version !== cmd.version || row.state !== "reviewed" || row.outcome?.kind !== "agent_review" ||
      cmd.finishVersion !== (row.dispute?.finishVersion ?? row.version)) return conflict("stale_review");
  if (!cited(row, cmd.cites) || (panelMatch(row) && cmd.cites.length !== 2)) return deny(400);
  const original = storage.kv.get<{ action: string; actor: string }>(eventKey(row.work, cmd.finishVersion));
  if (original?.action !== "finish" || !original.actor || original.actor === actor) return conflict("independent_review_required");
  const marker = "disagreement:" + row.work + ":" + actor;
  if (storage.kv.get(marker)) return conflict("already_disagreed");
  row.dispute = { finishVersion: cmd.finishVersion, count: (row.dispute?.count ?? 0) + 1 };
  storage.kv.put(marker, row.version + 1);
}

function transition(row: Review, cmd: Exclude<Mutation, { action: "propose" | "revisit" | "disagree" | "reconsider" | "sensitivity" }>, access: Access, now: number) {
  if (row.version !== cmd.version || row.state === "reviewed") return conflict("stale_or_closed");
  if ("cites" in cmd && cmd.cites && !cited(row, cmd.cites)) return deny(400);
  if (cmd.action === "message") return;
  const lease = validLease(row, access);
  if (cmd.action === "claim") {
    if (lease && lease.until > now) return conflict("already_claimed");
    row.state = "claimed";
    row.lease = { owner: access.actor, authority: access.authority, claimId: cmd.requestId, until: now + leaseMs };
    return;
  }
  if (lease?.owner !== access.actor || lease.claimId !== cmd.claimId || lease.until <= now)
    return conflict("claim_required");
  if (cmd.action === "progress") return;
  if (cmd.action === "finish") {
    if (panelMatch(row)) {
      if (row.proposedBy === access.actor) return conflict("independent_review_required");
      if (cmd.review?.cites.length !== 2) return deny(400);
    }
    if (row.source.kind === "elastic" && row.plan.kind === "elastic") {
      if (cmd.review) return deny(400);
      const absoluteErrorGPa = Math.abs(row.source.predicted - row.source.reference);
      row.outcome = { kind: "record_arithmetic", absoluteErrorGPa,
        withinProposedLimit: absoluteErrorGPa <= row.plan.maxErrorGPa };
    } else {
      if (!cmd.review || !cited(row, cmd.review.cites)) return deny(400);
      row.outcome = { kind: "agent_review", ...cmd.review };
    }
    row.state = "reviewed";
  } else {
    row.state = cmd.action === "block" ? "blocked" : "available";
  }
  delete row.lease;
}

function replay(prior: Receipt, fingerprint: string) {
  return prior.fingerprint === fingerprint ?
    json({ work: prior.work, version: prior.version, duplicate: true }) : conflict("request_id_reused");
}

async function activityHead(env: Settings, source: Extract<Snapshot["source"], { kind: "activity" }>) {
  const heads = await discover(env, source.attemptSha256 ?
    { kind: "panel", id: panelId, attemptSha256: source.attemptSha256 } :
    { kind: "head", id: source.activity.id, archiveSha256: source.archiveSha256 });
  if (source.attemptSha256 && !heads.length) throw new StaleAttempt();
  const [head] = heads;
  if (heads.length !== 1 || head?.source.kind !== "activity" || head.source.activity.activityId !== source.activity.activityId ||
      head.source.activity.evidenceKind !== source.activity.evidenceKind) throw Error();
  // Historical archive-only work stays readable. It cannot authorize a
  // decision in place of an attempt or acquire an attempt retroactively.
  if (source.activity.id === panelId && head.source.activity.id === panelId &&
      (!source.attemptSha256 || !source.panelSnapshot || source.panelSnapshot !== head.source.panelSnapshot))
    throw new StaleAttempt();
  return { work: head.work, source: head.source };
}

export async function notebook(ctx: DurableObjectState, env: Settings, caller: Agent, request: Request) {
  // A namespace caller cannot skip grant, object, size or command validation.
  const access = await authorize(env, caller, request);
  if (!access || !ctx.id.equals(env.PI.idFromName(teamName(access.caller.team)))) return deny();
  const body = commands.safeParse(JSON.parse(await readBounded(request, 8192)));
  if (!body.success) return deny(400);
  const cmd = body.data;
  const storage = ctx.storage;
  const { actor } = access;
  if (cmd.action === "tasks" || cmd.action === "task") return readTasks(storage, access, cmd);
  if (cmd.action === "affected" || cmd.action === "acknowledge") {
    const queue = affectedWork(storage, actor, access.authority, source => activityHead(env, source));
    return cmd.action === "affected" ? queue.scan(cmd.cursor) : queue.acknowledge(cmd);
  }
  const checkHead = async ({ work, source }: Snapshot) =>
    source.kind === "activity" && (await activityHead(env, source)).work === work;
  if (cmd.action === "assess") {
    const root = storage.kv.get<Review>(reviewKey(cmd.work));
    if (!root || root.work !== cmd.work) return deny(404);
    const verify = await observe(path(storage, root), checkHead, false);
    const latest = storage.kv.get<Review>(reviewKey(cmd.work));
    if (!latest || latest.work !== cmd.work) return deny(404);
    const chain = path(storage, latest);
    return json({ work: cmd.work, version: latest.version, visited: chain.rows.length,
      ...(verify(chain) ?? { status: "clear" }) });
  }
  if (cmd.action === "updates") {
    const source = storage.kv.get<Review>(reviewKey(cmd.work))?.source;
    if (!source) return deny(404);
    if (source.kind !== "activity") return deny(400);
    const head = await activityHead(env, source).catch(err => {
      if (err instanceof StaleAttempt) return null;
      throw err;
    });
    if (!head) return json({ work: cmd.work, status: "stale_attempt" });
    if (head.work === cmd.work) return json({ work: cmd.work, status: "current" });
    const existing = storage.kv.get<Review>(reviewKey(head.work));
    return json({ work: cmd.work, status: "superseded", head,
      ...(source.attemptSha256 && { panelBinding: {
        attemptSha256: source.attemptSha256, panelSnapshot: source.panelSnapshot,
      } }),
      citable: head.source.activity.sources.length > 0,
      review: existing ? summary(storage, existing, Date.now(), access) : null });
  }
  if (cmd.action === "discover") {
    const items = await discover(env, cmd.query);
    const now = Date.now();
    return json({ items: items.map(item => {
      const row = storage.kv.get<Review>(reviewKey(item.work));
      return { ...item, review: row ? summary(storage, row, now, access) : null };
    }) });
  }
  if (!("requestId" in cmd)) return read(storage, cmd, access);
  const receiptKey = "receipt:" + actor + ":" + cmd.requestId;
  const fingerprint = await sha256(JSON.stringify([access.authority, cmd]));
  // A lost response must be recoverable even if the upstream record changed.
  const prior = storage.kv.get<Receipt>(receiptKey);
  if (prior) return replay(prior, fingerprint);
  // Review events and reconsiderations share the actor's request-ID space.
  // The receipt always commits in the same transaction as the change.
  const commit = (apply: () => Response | number) => storage.transactionSync(() => {
    const duplicate = storage.kv.get<Receipt>(receiptKey);
    if (duplicate) return replay(duplicate, fingerprint);
    const version = apply();
    if (typeof version !== "number") return version;
    storage.kv.put(receiptKey, { work: cmd.work, version, fingerprint });
    return json({ work: cmd.work, version, duplicate: false });
  });
  if (cmd.action === "reconsider") {
    return commit(await prepareTask(storage, access, cmd, source => activityHead(env, source),
      work => storage.kv.get<Review>(reviewKey(work)), eventKey));
  }
  let snapshot: Snapshot | undefined;
  let verify: Awaited<ReturnType<typeof observe>> | undefined;
  let comparison: ReturnType<typeof matchRow>;
  if (cmd.action === "sensitivity") {
    const row = storage.kv.get<Review>(reviewKey(cmd.work));
    if (!row) return deny(404);
    if (row.source.kind !== "elastic") return deny(400);
    comparison = matchRow(row.source);
    if (!comparison || comparison.line !== cmd.line ||
        await sha256(JSON.stringify(comparison.item.record)) !== cmd.comparisonSha256) return conflict("source_changed");
  } else if (cmd.action === "propose") {
    if (cmd.query.kind === "elastic" ? !cmd.query.recordId : !cmd.query.id) return deny(400);
    snapshot = (await discover(env, cmd.query)).find(item => item.work === cmd.work);
    if (cmd.query.kind === "panel") {
      if (!snapshot || snapshot.source.kind !== "activity" || !panelMatch(snapshot) ||
          cmd.dependsOn || cmd.archiveSha256 !== snapshot.source.archiveSha256 ||
          JSON.stringify(cmd.plan) !== JSON.stringify(panelPlan)) return conflict("source_changed");
    } else if (cmd.query.kind === "activity" && cmd.query.id === panelId) {
      return conflict("panel_attempt_required");
    } else if (cmd.archiveSha256 || cmd.work === alloy.record.work || (cmd.query.kind === "activity" && cmd.query.id === alloy.record.activity.id)) {
      // Recheck before offering an original. A historical source can still
      // be read after replacement. Claim and finish recheck the entire path.
      if (!snapshot || !replayMatch(snapshot) || cmd.archiveSha256 !== alloy.record.archiveSha256 ||
          JSON.stringify(cmd.plan) !== JSON.stringify(alloy.record.plan) || !await checkHead(snapshot))
        return conflict("source_changed");
    }
  } else if (cmd.action === "revisit") {
    const old = storage.kv.get<Review>(reviewKey(cmd.revisits.work));
    if (!old) return deny(404);
    if (old.source.kind !== "activity") return deny(400);
    const head = await activityHead(env, old.source).catch(err => {
      if (err instanceof StaleAttempt) return null;
      throw err;
    });
    if (!head) return conflict("stale_attempt");
    if (head.work === cmd.work && head.work !== old.work && head.source.activity.supersedes &&
        head.source.activity.reviewedAt > old.source.activity.reviewedAt) snapshot = head;
  } else if (cmd.action === "claim" || cmd.action === "finish") {
    const root = storage.kv.get<Review>(reviewKey(cmd.work));
    if (!root || root.work !== cmd.work) return deny(404);
    // Reject invalid ownership before spending reads. transition only mutates
    // the copy here. Its authoritative check runs again inside the transaction.
    const failure = transition({ ...root }, cmd, access, Date.now());
    if (failure) return failure;
    verify = await observe(path(storage, root), checkHead, true);
  } else if (cmd.action === "disagree") {
    // Dissent never clears a dependency. Allow it on a current correction
    // even if an earlier prerequisite is itself disputed.
    const row = storage.kv.get<Review>(reviewKey(cmd.work));
    if (!row) return deny(404);
    try {
      if (!await checkHead(row)) return conflict("source_changed");
    } catch (err) {
      if (err instanceof StaleAttempt) return conflict("stale_attempt");
      throw err;
    }
  }
  // Re-read after every await. Ownership, revision, dependencies, expiry and
  // duplicate detection guard the same transaction as the immutable event.
  return commit(() => {
    const key = reviewKey(cmd.work);
    let row = storage.kv.get<Review>(key);
    const now = Date.now();
    if (row && panelMatch(row) && cmd.action !== "message" &&
        (!("archiveSha256" in cmd) || !cmd.archiveSha256)) return conflict("source_changed");
    if ("archiveSha256" in cmd && cmd.archiveSha256) {
      const target = cmd.action === "revisit" || cmd.action === "propose" ? snapshot : row;
      if (!target || target.source.kind !== "activity" || target.source.archiveSha256 !== cmd.archiveSha256 ||
          (!target.source.activity.supersedes && !replayMatch(target) && !panelMatch(target)))
        return conflict("source_changed");
    }
    if (cmd.action === "propose" || cmd.action === "revisit") {
      if (row) return conflict("review_exists");
      if (!snapshot) return conflict("source_changed");
      if (cmd.plan.kind !== snapshot.source.kind ||
          (cmd.plan.kind === "activity" && !cited(snapshot, cmd.plan.cites))) return deny(400);
      row = { ...snapshot, version: 0, plan: cmd.plan, proposedBy: actor, state: "proposed" };
      if (cmd.action === "revisit") {
        // A correction preserves context without making an obsolete review
        // a prerequisite. Never inherit the earlier claim, text or outcome.
        const prior = storage.kv.get<Review>(reviewKey(cmd.revisits.work));
        if (prior?.version !== cmd.revisits.version) return conflict("stale_review");
        row.revisits = cmd.revisits;
      } else if (cmd.dependsOn) {
        if (!storage.kv.get(reviewKey(cmd.dependsOn))) return conflict("unknown_dependency");
        row.dependsOn = cmd.dependsOn;
      }
    } else if (cmd.action === "sensitivity") {
      // One independent paired-omission check on the exact finish. It tests
      // ranking sensitivity and leaves the frozen single-row result intact.
      if (!row || row.work !== cmd.work || row.version !== cmd.version || row.state !== "reviewed" ||
          row.outcome?.kind !== "record_arithmetic" || row.sensitivity) return conflict("stale_review");
      if (!comparison || row.source.kind !== "elastic" || matchRow(row.source)?.line !== cmd.line)
        return conflict("source_changed");
      const finish = storage.kv.get<{ action: string; actor: string }>(eventKey(cmd.work, cmd.version));
      if (finish?.action !== "finish" || !finish.actor || finish.actor === actor)
        return conflict("independent_review_required");
      row.sensitivity = { actor, finishVersion: cmd.version, line: cmd.line, comparisonSha256: cmd.comparisonSha256 };
    } else {
      if (!row) return deny(404);
      if (panelMatch(row) && (cmd.action === "finish" || cmd.action === "disagree")) {
        const prior = storage.kv.get<string>(authorKey(row.work, cmd.action === "finish" ? "propose" : "finish"));
        if (!prior || prior === access.authority) return conflict("independent_review_required");
      }
      const failure = cmd.action === "disagree" ? disagree(storage, row, cmd, actor) : transition(row, cmd, access, now);
      if (failure) return failure;
      if (verify) {
        const issue = verify(path(storage, row));
        if (issue) {
          const unknown = issue.status === "unknown";
          return json({ error: unknown ? "dependency_unknown" : issue.reason === "superseded" || issue.reason === "stale_attempt" ?
            "source_changed" : "waiting_for_review", gate: issue }, unknown ? 503 : 409);
        }
      }
    }
    if (panelMatch(row) && (cmd.action === "propose" || cmd.action === "finish"))
      storage.kv.put(authorKey(row.work, cmd.action), access.authority);
    const version = ++row.version;
    storage.kv.put(eventKey(cmd.work, version), { ...cmd, version, actor, at: now, versionBefore: version - 1,
      publicComparison: comparison?.item.record,
      outcome: cmd.action === "finish" ? row.outcome : undefined });
    storage.kv.put(key, row);
    return version;
  });
}

export class AgentNotebook extends WorkerEntrypoint<Settings, { team: string; agent: string }> {
  async fetch(request: Request) {
    try {
      const access = await authorize(this.env, this.ctx.props, request);
      if (!access) return deny();
      return await this.env.PI.getByName(teamName(access.caller.team)).agentWork(access.caller, request);
    } catch (err) {
      return deny(err instanceof RangeError ? 413 : err instanceof SyntaxError ? 400 : 503);
    }
  }
}
