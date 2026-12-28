import { DurableObject } from "cloudflare:workers";
import { completion, deny, identity, json, PRIMARY, readBounded, reserve, type Settings } from "./common";
import { matchEvidence } from "./benchmark";
import { followUp, prompt, proposal, uuid, type Critique, type Decision, type FollowUp, type Proposal } from "./decision";
import { turn } from "./harness";
import { consolePage } from "./page";
import { notebook, type Agent } from "./agentNotebook";
import { configured, meterName } from "../google/provider";
import { GoogleMeter, type readTurn } from "../google/meter";
export { AgentNotebook } from "./agentNotebook";
export { AgentGoogle } from "../google/packet";
export { RoamBox, RoamInference } from "./roam";

declare global {
  namespace Cloudflare {
    interface GlobalProps {
      mainModule: typeof import("./worker");
      durableNamespaces: "PiChat" | "RoamBox";
    }
  }
}

type Entry = { id: string, text: string, answer?: string, benchmark?: true, material?: string, review?: { note: string, savedAt: number } };

export class PiChat extends DurableObject<Settings> {
  private busy = false;
  private meter?: GoogleMeter;
  private google() {
    if (!this.ctx.id.equals(this.env.PI.idFromName(meterName))) throw Error();
    return this.meter ??= new GoogleMeter(this.ctx.storage, this.env);
  }
  googleControl(input: unknown, generation?: string) {
    return this.google().operate(input, generation);
  }
  googleTurn(generation: string, turn: NonNullable<ReturnType<typeof readTurn>>) {
    return this.google().complete(generation, turn);
  }
  googlePacket(selector: unknown, request: Request) {
    return this.google().packet(selector, request);
  }
  private thread() { return this.ctx.storage.kv.get<number>("thread") ?? 1; }
  private decision(thread: number) {
    return this.ctx.storage.kv.get<Decision>("decision:" + thread);
  }
  agentWork(caller: Agent, request: Request) {
    return notebook(this.ctx, this.env, caller, request);
  }
  history(thread = this.thread()) {
    const entries = [...this.ctx.storage.kv.list<Entry>({ prefix: "turn:" + thread + ":" })].map(([, value]) => value);
    const chat = { thread, current: this.thread(), entries, busy: this.busy };
    const decision = this.decision(thread);
    if (!decision) return chat;
    const critique = this.ctx.storage.kv.get<Critique>("critique:" + thread);
    return { ...chat, decision, critique };
  }
  // Read decisions and legacy first-turn notes by chat number to include prior
  // releases without a migration, index writes or an unbounded history scan.
  notes(end = this.thread()) {
    if (!Number.isSafeInteger(end) || end < 1 || end > this.thread()) return deny(400);
    const start = Math.max(1, end - 11);
    const items = [];
    for (let thread = end; thread >= start; thread--) {
      const decision = this.decision(thread);
      if (decision) {
        items.push({ thread, material: decision.material, savedAt: decision.savedAt, preview: Array.from(decision.hypothesis).slice(0, 100).join("") });
        continue;
      }
      const first = this.ctx.storage.kv.get<Entry>("turn:" + thread + ":00");
      if (first?.benchmark && first.answer && first.review) {
        const { savedAt, note } = first.review;
        items.push({ thread, material: first.material, savedAt, preview: Array.from(note).slice(0, 100).join("") });
      }
    }
    return json({ start, end, items });
  }
  propose(thread: number, input: Proposal) {
    const data = proposal(input);
    if (!Number.isSafeInteger(thread) || thread < 1 || !data) return deny(400);
    const existing = this.decision(thread);
    if (existing) {
      const same = existing.id === data.id && existing.evidence === data.evidence &&
        existing.hypothesis === data.hypothesis && existing.criterion === data.criterion &&
        existing.observation?.source === data.observation?.source && existing.observation?.result === data.observation?.result;
      return same ? json(this.history(thread)) : deny(409);
    }
    if (thread !== this.thread() || this.history(thread).entries.length) return deny(409);
    this.ctx.storage.kv.put("decision:" + thread, { ...data, author: "human", savedAt: Date.now(), updates: [] });
    return json(this.history(thread));
  }
  append(thread: number, decisionId: string, input: FollowUp) {
    const data = followUp(input);
    if (!Number.isSafeInteger(thread) || thread < 1 || !data) return deny(400);
    const original = this.decision(thread);
    if (!original || decisionId !== original.id || data.id === decisionId) return deny(409);
    const prior = original.updates.find(item => item.id === data.id);
    if (prior) return prior.kind === data.kind && prior.text === data.text && prior.source === data.source
      ? json(this.history(thread)) : deny(409);
    if (original.updates.length >= 12) return deny(409);
    original.updates.push({ ...data, author: "human", savedAt: Date.now() });
    this.ctx.storage.kv.put("decision:" + thread, original);
    return json(this.history(thread));
  }
  async critique(thread: number, decisionId: string) {
    if (!Number.isSafeInteger(thread) || thread < 1) return deny(400);
    const original = this.decision(thread);
    if (!original || decisionId !== original.id) return deny(409);
    const storage = this.ctx.storage;
    const key = "critique:" + thread;
    // One explicit attempt per decision. Do not replay an interrupted dispatch.
    if (storage.kv.get(key)) return json(this.history(thread));
    if (this.busy) return deny(409);
    if (!reserve(storage)) return deny(429);
    this.busy = true;
    const attempt = { author: "pi", startedAt: Date.now() };
    try {
      storage.kv.put(key, attempt);
      const answer = await turn(storage, PRIMARY, decisionId, prompt(original),
        body => completion(this.env, "pi", body), "critique_" + thread + "_");
      // Never rewrite the human record after awaiting inference.
      storage.kv.put(key, { ...attempt, answer });
    } catch { return deny(502); }
    finally { this.busy = false; }
    return json(this.history(thread));
  }
  fresh(thread: number) {
    if (this.busy || thread !== this.thread() || (!this.decision(thread) && !this.history().entries.length)) return deny(409);
    this.ctx.storage.kv.put("thread", thread + 1);
    return json(this.history());
  }
  review(thread: number, id: string, note: string) {
    if (!Number.isSafeInteger(thread) || thread < 1 || thread > this.thread() ||
        typeof note !== "string" || !note.trim() || note.length > 1000) return deny(400);
    const key = "turn:" + thread + ":00";
    const entry = this.ctx.storage.kv.get<Entry>(key);
    if (!entry?.benchmark || !entry.answer || entry.id !== id || this.busy) return deny(409);
    if (entry.review) return entry.review.note === note ? json(this.history(thread)) : deny(409);
    this.ctx.storage.kv.put(key, { ...entry, review: { note, savedAt: Date.now() } });
    return json(this.history(thread));
  }
  async ask(thread: number, id: string, text: string, isBenchmark = false) {
    if (!Number.isSafeInteger(thread) || thread !== this.thread() || typeof id !== "string" || !uuid.test(id) ||
        typeof text !== "string" || !text.trim() || text.length > 4096) return deny(400);
    if (this.busy || this.decision(thread)) return deny(409);
    const storage = this.ctx.storage;
    const state = this.history();
    const prior = state.entries.find(entry => entry.id === id);
    if (prior) return prior.text === text && !!prior.benchmark === isBenchmark && prior.answer ? json(state) : deny(409);
    if (state.entries.length >= 24 || state.entries.some(entry => !entry.answer)) return deny(409);
    const selected = isBenchmark ? matchEvidence(text) : undefined;
    if (isBenchmark && (state.entries.length || !selected)) return deny(409);
    const key = "turn:" + thread + ":" + String(state.entries.length).padStart(2, "0");
    if (!reserve(storage)) return deny(429);
    this.busy = true;
    try {
      const entry: Entry = selected ? { id, text, benchmark: true, material: selected.material } : { id, text };
      storage.kv.put(key, entry);
      const answer = await turn(storage, PRIMARY, id, text, body => completion(this.env, "pi", body), "pi_" + thread + "_");
      storage.kv.put(key, { ...entry, answer });
    } catch { return deny(502); }
    finally { this.busy = false; }
    return json(this.history());
  }
}

// An allowlist prevents Access assertions, cookies, client tokens and arbitrary
// forwarded headers from entering the container. Preserve Roam's own protocol.
export function toRoam(request: Request, host: string) {
  const headers = new Headers({ Host: host });
  for (const name of ["Accept", "Accept-Language", "Authorization", "Content-Type", "Origin", "User-Agent",
    "Upgrade", "Sec-WebSocket-Key", "Sec-WebSocket-Version", "Sec-WebSocket-Protocol"]) {
    const value = request.headers.get(name);
    if (value) headers.set(name, value);
  }
  const target = new URL(request.url);
  target.protocol = "http:";
  return new Request(target, { method: request.method, headers, body: request.body, redirect: "manual" });
}

export default {
  async fetch(request: Request, env: Settings) {
    try {
      const url = new URL(request.url);
      const origin = request.headers.get("Origin");
      const websocket = request.headers.get("Upgrade")?.toLowerCase() === "websocket";
      const api = url.pathname.startsWith("/rhizo/");
      if ((origin && origin !== url.origin) || ((request.method !== "GET" || websocket) && origin !== url.origin) ||
          !["GET", "POST"].includes(request.method) || (websocket && url.pathname !== "/chord")) return deny();
      const user = await identity(request, env);
      if (!user) return deny();
      // Human records stay available if the AI binding is missing. Keep
      // inference and Roam closed in that case, after normal Access checks.
      if (!env.AI && !["/rhizo", "/rhizo/status", "/rhizo/new", "/rhizo/notes", "/rhizo/review",
        "/rhizo/propose", "/rhizo/append"].includes(url.pathname)) return deny(503);
      if (url.pathname === "/rhizo") return request.method === "GET" ? consolePage(!!configured(env)) : deny(405);
      const box = env.ROAM.getByName(user.name);
      if (!api) {
        if (/^\/(?:_pi-roam|_p4)\/invite(?:\/|$)/.test(url.pathname)) return deny();
        if (websocket && ((await box.status()).activeUntil ?? Infinity) > user.expires) return deny();
        if (url.pathname === "/" && request.method === "GET" && !(await box.status()).activeUntil)
          return Response.redirect(url.origin + "/rhizo", 303);
        return await box.fetch(toRoam(request, url.host));
      }
      if (url.search || request.method !== "POST" ||
          request.headers.get("Content-Type")?.split(";")[0] !== "application/json") return deny(400);
      const body = JSON.parse(await readBounded(request, 16384));
      if (!body || typeof body !== "object" || Array.isArray(body)) return deny(400);
      const chat = env.PI.getByName(user.name);
      switch (url.pathname) {
        case "/rhizo/google": {
          if (!configured(env)) return deny(404);
          const generation = body.action === "approve" ? await box.googleSession() : undefined;
          return await env.PI.getByName(meterName).googleControl(body, generation);
        }
        case "/rhizo/status": {
          if (body.thread !== undefined && (!Number.isSafeInteger(body.thread) || body.thread < 1)) return deny(400);
          return json({ chat: await chat.history(body.thread), roam: await box.status() });
        }
        case "/rhizo/ask": return await chat.ask(body.thread, body.id, body.text, body.benchmark === true);
        case "/rhizo/propose": return await chat.propose(body.thread, body);
        case "/rhizo/append": return await chat.append(body.thread, body.decisionId, body);
        case "/rhizo/critique": return await chat.critique(body.thread, body.decisionId);
        case "/rhizo/notes": return await chat.notes(body.end);
        case "/rhizo/review": return await chat.review(body.thread, body.id, body.note);
        case "/rhizo/new": return await chat.fresh(body.thread);
        case "/rhizo/open": return await box.open(url.host, user.expires, body.recover === true);
        case "/rhizo/save": return await box.sleep();
        default: return deny(404);
      }
    } catch (error) {
      return deny(error instanceof RangeError ? 413 : error instanceof SyntaxError ? 400 : 503);
    }
  },
} satisfies ExportedHandler<Settings>;
