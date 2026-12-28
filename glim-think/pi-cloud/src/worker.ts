import { DurableObject } from "cloudflare:workers";
import { completion, deny, identity, json, PRIMARY, readBounded, reserve, type Settings } from "./common";
import { benchmark } from "./benchmark";
import { turn } from "./harness";
import { consolePage } from "./page";
export { RoamBox, RoamInference } from "./roam";

declare global {
  namespace Cloudflare {
    interface GlobalProps {
      mainModule: typeof import("./worker");
      durableNamespaces: "PiChat" | "RoamBox";
    }
  }
}

type Entry = { id: string, text: string, answer?: string, benchmark?: true, review?: { note: string, savedAt: number } };
const uuid = /^[a-f0-9]{8}-[a-f0-9]{4}-4[a-f0-9]{3}-[89ab][a-f0-9]{3}-[a-f0-9]{12}$/;

export class PiChat extends DurableObject<Settings> {
  private busy = false;
  private thread() { return this.ctx.storage.kv.get<number>("thread") ?? 1; }
  history(thread = this.thread()) {
    const entries = [...this.ctx.storage.kv.list<Entry>({ prefix: "turn:" + thread + ":" })].map(([, value]) => value);
    return { thread, current: this.thread(), entries, busy: this.busy };
  }
  // Notes live only on the first turn. Page by chat number to include prior
  // releases without a migration, index writes or an unbounded history scan.
  notes(end = this.thread()) {
    if (!Number.isSafeInteger(end) || end < 1 || end > this.thread()) return deny(400);
    const start = Math.max(1, end - 11);
    const items = [];
    for (let thread = end; thread >= start; thread--) {
      const first = this.ctx.storage.kv.get<Entry>("turn:" + thread + ":00");
      if (first?.benchmark && first.answer && first.review) {
        const { savedAt, note } = first.review;
        items.push({ thread, savedAt, preview: Array.from(note).slice(0, 100).join("") });
      }
    }
    return json({ start, end, items });
  }
  fresh(thread: number) {
    if (this.busy || thread !== this.thread() || !this.history().entries.length) return deny(409);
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
    if (this.busy) return deny(409);
    const storage = this.ctx.storage;
    const state = this.history();
    const prior = state.entries.find(entry => entry.id === id);
    if (prior) return prior.text === text && !!prior.benchmark === isBenchmark && prior.answer ? json(state) : deny(409);
    if (state.entries.length >= 24 || state.entries.some(entry => !entry.answer)) return deny(409);
    if (isBenchmark && (state.entries.length || text !== benchmark)) return deny(409);
    const key = "turn:" + thread + ":" + String(state.entries.length).padStart(2, "0");
    if (!reserve(storage)) return deny(429);
    this.busy = true;
    try {
      storage.kv.put(key, { id, text });
      const answer = await turn(storage, PRIMARY, id, text, body => completion(this.env, "pi", body), "pi_" + thread + "_");
      storage.kv.put(key, isBenchmark ? { id, text, answer, benchmark: true } : { id, text, answer });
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
      if (url.pathname === "/rhizo") return request.method === "GET" ? consolePage() : deny(405);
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
        case "/rhizo/status": {
          if (body.thread !== undefined && (!Number.isSafeInteger(body.thread) || body.thread < 1)) return deny(400);
          return json({ chat: await chat.history(body.thread), roam: await box.status() });
        }
        case "/rhizo/ask": return await chat.ask(body.thread, body.id, body.text, body.benchmark === true);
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
