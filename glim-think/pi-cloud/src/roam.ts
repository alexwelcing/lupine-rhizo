import { DurableObject, WorkerEntrypoint } from "cloudflare:workers";
import { completion, deny, json, PRIMARY, privateHeaders, readBounded, reserve, textCompletion, type Settings } from "./common";
import { configured, endpoint, meterName, model } from "../google/provider";
import { marker, readTurn } from "../google/meter";

type Lease = { control: string, generation: string, until: number, phase: 'starting' | 'ready' | 'closing', google?: true };
type Destination = { id: string, generation: string };
const limit = 16 * 1024 * 1024;
const idle = 40 * 60000;
const asBytes = (buffer: ArrayBuffer) => new Uint8Array(buffer);

// Internal loopback only. Each path accepts exactly one pinned model.
// Credentials, including Access JWTs, never cross into the Roam process.
export class RoamInference extends WorkerEntrypoint<Settings, Destination> {
  async fetch(request: Request) {
    const google = request.url === endpoint;
    if (request.method !== "POST" || (!google && request.url !== "http://rhizo.internal/v1/chat/completions") ||
        request.headers.get("content-type")?.split(";")[0] !== "application/json") return deny();
    try {
      const body = JSON.parse(await readBounded(request, 131072));
      const { id, generation } = this.ctx.props;
      const owner = this.env.ROAM.get(this.env.ROAM.idFromString(id));
      if (google) {
        const turn = readTurn(body);
        if (!turn || configured(this.env)?.mode !== "enabled") return deny();
        if (!await owner.charge(generation, true)) return deny(429);
        const result = await this.env.PI.getByName(meterName).googleTurn(generation, turn);
        if (!result.ok) return result;
        return textCompletion(model, (await result.json<{content: string}>()).content, turn.stream);
      }
      // Do not silently send an approval pasted under the wrong model to Workers AI.
      if (body?.model !== PRIMARY || JSON.stringify(body.messages ?? []).includes(marker)) return deny();
      if (!await owner.charge(generation)) return deny(429);
      return await completion(this.env, "roam", body);
    } catch { return deny(503); }
  }
}

export class RoamBox extends DurableObject<Settings> {
  private busy = false;
  constructor(ctx: DurableObjectState, env: Settings) {
    super(ctx, env);
    if (ctx.container?.running) {
      void ctx.blockConcurrencyWhile(async () => {
        await ctx.container!.setInactivityTimeout(idle);
        const lease = this.lease();
        if (lease?.phase === 'ready') await this.intercept(lease);
      });
    }
  }

  private lease() { return this.ctx.storage.kv.get<Lease>("lease"); }
  private current() {
    const lease = this.lease();
    return !this.busy && this.ctx.container?.running && lease?.phase === 'ready' && lease.until > Date.now() ? lease : null;
  }
  private intercept(lease: Lease) {
    const props = { id: this.ctx.id.toString(), generation: lease.generation };
    return this.ctx.container!.interceptOutboundHttp("rhizo.internal", this.ctx.exports.RoamInference({ props }));
  }
  googleSession() {
    const lease = this.current();
    return lease?.google ? lease.generation : undefined;
  }
  charge(generation: string, google = false) {
    const lease = this.current();
    return !!lease && (!google || !!lease.google) && generation === lease.generation && reserve(this.ctx.storage);
  }

  status() {
    const active = this.current();
    return { activeUntil: active?.until ?? null, lastSave: this.ctx.storage.kv.get<number>("saved") ?? null,
      interrupted: !!this.lease() && !this.ctx.container?.running, busy: this.busy,
      needsSave: !!this.lease() && !!this.ctx.container?.running && !active };
  }

  private control(lease: Lease, path: "start" | "link" | "save", body?: Uint8Array<ArrayBuffer>) {
    return this.ctx.container!.getTcpPort(8788).fetch("http://control/" + path, {
      method: "POST", headers: { Authorization: "Bearer " + lease.control }, body,
      redirect: "manual", signal: AbortSignal.timeout(45000),
    });
  }

  // A single SQLite transaction replaces the last good checkpoint. Never restore
  // a subset, mix generations, or fall back to a new empty profile on failure.
  private checkpoint() {
    const storage = this.ctx.storage;
    const length = storage.kv.get<number>("size");
    if (length === undefined) return;
    if (!Number.isSafeInteger(length) || length < 1 || length > limit) throw Error();
    const bytes = new Uint8Array(length);
    let index = 0;
    for (const row of storage.sql.exec<{ part: number, data: ArrayBuffer }>(
      "SELECT part, data FROM checkpoint ORDER BY part")) {
      if (row.part !== index) throw Error();
      bytes.set(asBytes(row.data), index * 524288);
      index++;
    }
    if (index !== Math.ceil(length / 524288)) throw Error();
    return bytes;
  }

  async open(host: string, expires: number, recover: boolean) {
    if (this.busy) return deny(409);
    const container = this.ctx.container;
    if (!container || expires < Date.now() + 60000) return deny();
    let lease = this.current();
    if (!lease && (container.running || (this.lease() && !recover))) return deny(409);
    this.busy = true;
    try {
      if (!lease) {
        const snapshot = this.checkpoint();
        lease = { phase: 'starting', control: crypto.randomUUID(), generation: crypto.randomUUID(),
          ...(configured(this.env)?.mode === "enabled" ? { google: true } : {}),
          until: Math.min(expires, Date.now() + 30 * 60000) };
        await this.ctx.storage.setAlarm(lease.until);
        this.ctx.storage.kv.put("lease", lease);
        await this.intercept(lease);
        container.start({ image: container.images.base, enableInternet: false, instance: "standard-1",
          env: { PUBLIC_HOST: host, PRIMARY, CONTROL: lease.control, UNTIL: String(lease.until) } });
        await container.setInactivityTimeout(idle);
        // Only retry a side-effect-free readiness check. Never replay boot or a login.
        const port = container.getTcpPort(8788);
        for (let attempt = 0;; attempt++) {
          try {
            const probe = await port.fetch("http://control/", { signal: AbortSignal.timeout(1000) });
            if (probe.status === 403) break;
          } catch { /* starting */ }
          if (attempt >= 40) throw Error();
          await new Promise(resolve => setTimeout(resolve, 400));
        }
        const started = await this.control(lease, "start", snapshot);
        if (!started.ok || await started.text() !== "ready" || lease.until <= Date.now()) throw Error();
        lease.phase = "ready";
        this.ctx.storage.kv.put("lease", lease);
      }
      const link = await this.control(lease, "link");
      const fragment = await link.text();
      if (!link.ok || !/^[a-zA-Z0-9_-]{20,256}$/.test(fragment) || lease.until <= Date.now()) throw Error();
      return json({ path: "/_pi-roam/sign-in/owner/#" + fragment });
    } catch {
      if (lease?.phase === "starting" && container.running) await container.destroy();
      // A failed link must never discard the running server's unsaved changes.
      return deny(503);
    } finally { this.busy = false; }
  }

  private async save() {
    const { container, storage } = this.ctx;
    const lease = this.lease();
    if (this.busy || !lease || lease.phase === "starting" || !container?.running) throw Error();
    this.busy = true;
    try {
      storage.kv.put("lease", { ...lease, phase: "closing" });
      const response = await this.control(lease, "save");
      if (!response.ok) throw Error();
      const buffer = await response.arrayBuffer();
      if (buffer.byteLength > limit || !buffer.byteLength) throw Error();
      storage.transactionSync(() => {
        storage.sql.exec("CREATE TABLE IF NOT EXISTS checkpoint (part INTEGER PRIMARY KEY, data BLOB NOT NULL)");
        storage.sql.exec("DELETE FROM checkpoint");
        for (let offset = 0; offset < buffer.byteLength; offset += 524288) {
          storage.sql.exec("INSERT INTO checkpoint VALUES (?,?)", offset / 524288, buffer.slice(offset, offset + 524288));
        }
        storage.kv.put("size", buffer.byteLength);
        storage.kv.put("saved", Date.now());
        storage.kv.delete("lease");
      });
      await storage.sync();
      await container.destroy();
      await storage.deleteAlarm();
    } finally { this.busy = false; }
  }
  async sleep() {
    try { await this.save(); return json(this.status()); }
    catch { return deny(503); }
  }
  async alarm() {
    const lease = this.lease();
    if (!this.ctx.container?.running) return;
    if (!lease || lease.phase === "starting" || Date.now() > lease.until + 120000)
      return this.ctx.container.destroy();
    if (lease.until > Date.now()) return this.ctx.storage.setAlarm(lease.until);
    await this.save();
  }

  async fetch(request: Request) {
    if (!this.current()) return deny(409);
    const response = await this.ctx.container!.getTcpPort(8787).fetch(request);
    if (response.webSocket) return response;
    const headers = new Headers(response.headers);
    headers.delete("set-cookie");
    headers.delete("access-control-allow-origin");
    for (const [key, value] of Object.entries(privateHeaders)) headers.set(key, value);
    return new Response(response.body, { status: response.status, headers });
  }
}
