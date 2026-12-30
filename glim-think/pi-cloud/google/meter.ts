import { z } from "zod";
import { agendaTaskId } from "../../src/agenda";
import { deny, json } from "../src/common";
import { benchmark } from "../src/benchmark";
import { authorizePacket } from "./packet";
import { agenda } from "./target";
import { alias, configured, generate, hold, model, probe, prompt, provider, selection,
  type GoogleSettings, type Policy, type Route } from "./provider";

export const marker = "RHIZO-GOOGLE-V1 ";
const end = "\nEND-RHIZO-GOOGLE";
const id = z.uuidv4();
const command = z.discriminatedUnion("action", [
  z.strictObject({ action: z.literal("status") }),
  z.strictObject({ action: z.literal("ledger"), agenda: z.literal(agenda), after: id.optional() }),
  z.strictObject({ action: z.literal("probe") }),
  z.strictObject({ action: z.literal("stop") }),
  z.strictObject({ action: z.literal("approve"), ...selection, agent: alias, text: prompt }),
]);
type Permit = { id: string, textHash: string, session: string, agent: string, until: number };
type Seat = { id: string, agent: string, until: number };
function counters() {
  return { attempts: 0, micros: 0, input: 0, output: 0, ok: 0, refused: 0, throttled: 0, failed: 0 };
}
type Counts = ReturnType<typeof counters>;
type State = {
  revision: number, fingerprint: string, stopped: boolean,
  permits: Permit[], active: Seat[], total: Counts, agents: (Counts & { agent: string })[],
};
const key = "google:spend";
const taskId = agendaTaskId("verification", "Ni", "now");
const prefix = key + ":agenda:" + taskId + ":";
type Receipt = { task: string, agent: string, packet: string, revision: number, digest: string,
  startedAt: number, until: number, outcome: string, micros: number };
const hash = async (text: string) => {
  const bytes = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return Array.from(new Uint8Array(bytes), b => b.toString(16).padStart(2, "0")).join("");
};

function available(used: Counts, limit: Policy | Policy["agents"][number], active: number) {
  return active < limit.concurrent && used.attempts < limit.attempts && used.micros + hold <= limit.budgetMicros;
}

// Only an Access-verified operator may authorize a prompt. Roam is untrusted,
// including its session metadata, role labels, tools and surrounding history.
// The opaque ID selects one already approved message in this lease.
export function readTurn(body: unknown) {
  const parsed = z.object({ model: z.literal(model), stream: z.boolean().optional(),
    messages: z.array(z.unknown()).min(1).max(256) }).safeParse(body);
  if (!parsed.success) return;
  const last = z.object({ role: z.literal("user"), content: z.union([z.string(),
    z.array(z.object({ type: z.literal("text"), text: z.string() })).transform(parts => parts.map(p => p.text).join("")),
  ]) }).safeParse(parsed.data.messages.at(-1));
  if (!last.success) return;
  const parts = last.data.content.split(marker);
  if (parts.length !== 2) return;
  const request = parts[1];
  const boundary = request.indexOf("\n");
  const requestId = id.safeParse(request.slice(0, boundary));
  const finish = request.indexOf(end);
  if (boundary < 0 || !requestId.success || finish < boundary) return;
  const value = prompt.safeParse(request.slice(boundary + 1, finish));
  if (value.success) return { id: requestId.data, text: value.data, stream: parsed.data.stream === true };
}

// One reserved Pi object for every operator and agent. No budget bucket is
// derived from a request field, a thread, an account token or a UTC rollover.
export class GoogleMeter {
  private pending = new Map<string, AbortController>();
  private storage: DurableObjectStorage;
  private env: GoogleSettings;
  constructor(storage: DurableObjectStorage, env: GoogleSettings) {
    this.storage = storage;
    this.env = env;
  }

  private state() {
    const state = this.storage.kv.get<State>(key) ?? {
      revision: 0, fingerprint: "", stopped: false, active: [], permits: [], total: counters(), agents: [],
    };
    const now = Date.now();
    state.permits = state.permits.filter(p => p.until > now);
    state.active = state.active.filter(a => a.until > now);
    return state;
  }

  private async current() {
    const route = configured(this.env);
    if (!route) return;
    const { policy, mode } = route;
    const fingerprint = await hash(JSON.stringify([mode, policy]));
    const state = this.state();
    if (state.revision > policy.revision ||
        (state.revision === policy.revision && state.fingerprint !== fingerprint)) return;
    if (state.revision < policy.revision) {
      // A new reviewed version retires all prior authorizations. Preserve
      // lifetime charges and outstanding holds across rotations and rollback.
      state.permits = [];
      state.revision = policy.revision;
      state.fingerprint = fingerprint;
      state.stopped = false;
      this.storage.kv.put(key, state);
    }
    return { route, fingerprint };
  }

  async operate(input: unknown, session?: string) {
    const parsed = command.safeParse(input);
    if (!parsed.success) return deny(400);
    const current = await this.current();
    if (!current) return deny();
    const { route, fingerprint } = current;
    const { policy, mode } = route;
    const op = parsed.data;
    const textHash = op.action === "approve" ? await hash(op.text) : "";
    const state = this.state();
    if (state.fingerprint !== fingerprint) return deny();
    if (op.action === "ledger") {
      if (op.agenda !== taskId) return deny();
      const rows = [...this.storage.kv.list<Receipt>({ prefix, limit: 13,
        ...(op.after && { startAfter: prefix + op.after }) })].map(([, row]) => row);
      const items = rows.slice(0,12).map(row => row.outcome === "reserved" && row.until <= Date.now()
        ? { ...row, outcome: "unconfirmed" } : row);
      return json({ agenda: taskId, concept: "agenda/" + taskId, kind: "model-advice", items,
        next: rows.length > items.length ? items.at(-1)!.task : null });
    }
    if (op.action === "status") {
      return json({ provider, model, mode, hold, stopped: state.stopped, expiresAt: policy.expiresAt,
        revision: policy.revision, packet: !!policy.packet, concurrent: policy.concurrent,
        budgetMicros: policy.budgetMicros, attempts: policy.attempts, total: state.total, active: state.active.length,
        agents: policy.agents.map(limit => ({ ...limit, used: state.agents.find(a => a.agent === limit.agent) ?? counters() })) });
    }
    if (op.action === "stop") {
      state.stopped = true;
      state.permits = [];
      this.storage.kv.put(key, state);
      for (const controller of this.pending.values()) controller.abort();
      return json({ stopped: true });
    }
    if (state.stopped || policy.expiresAt <= Date.now()) return deny();
    if (op.action === "probe") {
      try {
        const status = await probe(route);
        return status === 200 ? json({ predictPermission: true }) : deny(status);
      } catch { return deny(503); }
    }
    const limit = policy.agents.find(a => a.agent === op.agent);
    if (!session || policy.packet || mode !== "enabled" || !limit ||
        op.text.includes(marker) || op.text.includes(end)) return deny();
    const ticket = crypto.randomUUID();
    const until = Math.min(limit.expiresAt ?? policy.expiresAt, policy.expiresAt, Date.now() + 300_000);
    if (until <= Date.now()) return deny();
    // At most one unconsumed approval per agent. Replacing it revokes it.
    state.permits = state.permits.filter(p => p.agent !== op.agent);
    state.permits.push({ id: ticket, session, textHash, until, agent: op.agent });
    this.storage.kv.put(key, state);
    return json({ until, command: marker + ticket + "\n" + op.text + end });
  }

  async packet(selector: unknown, request: Request) {
    const current = await this.current();
    if (!current) return deny();
    const permit = await authorizePacket(current.route, selector, request).catch(() => undefined);
    if (!permit) return deny();
    const { op, agent, until } = permit;
    const state = this.state();
    if (state.stopped || state.fingerprint !== current.fingerprint || until <= Date.now()) return deny();
    if (op.agenda !== taskId || this.storage.kv.get(prefix + op.task)) return deny(409);
    if (op.action === "check") {
      if (state.total.attempts || state.total.micros || state.active.length) return deny();
      return json({ ...op, agent, kind: "dry-run", attempts: 0, micros: 0 });
    }
    // One task ID across all policy rotations, identical retries and fresh
    // signed assertions. Its tombstone survives even an ambiguous dispatch.
    const result = await this.dispatch(current, state, { id: op.task, agent, until }, benchmark, true);
    if (!result.ok) return result;
    return json({ ...op, agent, kind: "model-advice", content: (await result.json<{content:string}>()).content });
  }

  async complete(session: string, turn: NonNullable<ReturnType<typeof readTurn>>) {
    const current = await this.current();
    if (!current || current.route.mode !== "enabled" || current.route.policy.packet) return deny();
    const textHash = await hash(turn.text);
    // All reads, one-shot consumption and both holds commit as one write,
    // without yielding to a competing request.
    const state = this.state();
    const permit = state.permits.find(p => p.id === turn.id);
    if (!session || state.stopped || state.fingerprint !== current.fingerprint || !permit ||
        permit.session !== session || permit.textHash !== textHash) return deny();
    state.permits = state.permits.filter(p => p.id !== turn.id);
    return this.dispatch(current, state, permit, turn.text, false);
  }

  private async dispatch({route, fingerprint}: {route: Route, fingerprint: string},
      state: State, permit: Seat, value: string, packet: boolean) {
    const { policy } = route;
    const limit = policy.agents.find(a => a.agent === permit.agent);
    if (!limit || route.mode !== "enabled" || permit.until <= Date.now()) return deny();
    const used = state.agents.find(a => a.agent === permit.agent) ?? { agent: permit.agent, ...counters() };
    if (!available(state.total, policy, state.active.length) ||
        !available(used, limit, state.active.filter(s => s.agent === permit.agent).length)) {
      this.storage.kv.put(key, state);
      return deny(429);
    }
    if (!state.agents.includes(used)) {
      if (state.agents.length >= 32) return deny();
      state.agents.push(used);
    }
    for (const bucket of [used, state.total]) {
      bucket.attempts++;
      bucket.micros += hold;
    }
    const until = Math.min(Date.now() + 45_000, permit.until);
    state.active.push({ id: permit.id, agent: permit.agent, until });
    // The agenda receipt in Pi's spend ledger doubles as the durable
    // single-use fence. Never claim or complete the scientific task itself.
    const receipt = packet && policy.packet ? {
      task: permit.id, agent: permit.agent, packet: policy.packet.id, digest: policy.packet.digest,
      provider, model, revision: policy.revision, startedAt: Date.now(), until, outcome: "reserved", micros: hold,
    } : undefined;
    const record = (next: State, outcome?: string, micros = hold) => this.storage.transactionSync(() => {
      if (receipt) this.storage.kv.put(prefix + permit.id, outcome ?
        { ...receipt, settledAt: Date.now(), outcome, micros } : receipt);
      this.storage.kv.put(key, next);
    });
    record(state);
    await this.storage.sync();

    // Re-check withdrawal after the output gate. On a crash or ambiguous
    // outcome the full charge survives. Never replay a provider request.
    const controller = new AbortController();
    const before = this.state();
    if (before.stopped || before.fingerprint !== fingerprint || until <= Date.now()) return deny();
    const signal = AbortSignal.any([controller.signal, AbortSignal.timeout(Math.max(1, until - Date.now()))]);
    this.pending.set(permit.id, controller);
    try {
      const result = await generate(route, value, signal).catch(() => ({ status: 503 } as const));
      const latest = this.state();
      latest.active = latest.active.filter(s => s.id !== permit.id);
      const revoked = latest.stopped || latest.fingerprint !== fingerprint || signal.aborted || until <= Date.now();
      const success = !revoked && "content" in result && result.content !== undefined ? result : undefined;
      for (const bucket of [latest.total, latest.agents.find(a => a.agent === permit.agent)!]) {
        if (success) {
          bucket.micros -= hold - success.micros;
          bucket.input += success.input;
          bucket.output += success.output;
          bucket.ok++;
        } else if (result.status === 429) bucket.throttled++;
        else if ([401, 403].includes(result.status)) bucket.refused++;
        else bucket.failed++;
      }
      record(latest, success ? "returned" : revoked ? "withdrawn" : result.status === 429 ? "throttled" :
        [401, 403].includes(result.status) ? "refused" : "failed", success?.micros);
      return success ? json({ content: success.content }) : deny(revoked ? 403 : result.status);
    } finally { this.pending.delete(permit.id); }
  }
}
