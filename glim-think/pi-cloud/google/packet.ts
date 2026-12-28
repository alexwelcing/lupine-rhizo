// A private service binding. Props select an alias, never confer authority.
// Verify in the meter as well for direct namespace calls. Caller OIDC and
// Google's federated credentials have different issuers and audiences.
import { WorkerEntrypoint } from "cloudflare:workers";
import { createRemoteJWKSet, jwtVerify } from "jose";
import { z } from "zod";
import { publicActivitySha256 } from "../../src/workspace/researchActivityContracts";
import { benchmark } from "../src/benchmark";
import { deny, readBounded, type Settings } from "../src/common";
import { agenda, packetAudience } from "./target";
import { alias, configured, meterName, selection, type Route } from "./provider";

const url = "https://rhizo.internal/google/packet";
const selector = z.strictObject({ agent: alias });
const command = z.strictObject({
  ...selection, action: z.enum(["check", "execute"]), packet: z.uuidv4(), task: z.uuidv4(),
  revision: z.int().positive(), agenda: z.literal(agenda), digest: z.string().regex(/^[a-f0-9]{64}$/),
});
const keys = new Map<string, ReturnType<typeof createRemoteJWKSet>>();

export async function authorizePacket(route: Route, props: unknown, request: Request) {
  const { packet, revision, agents } = route.policy;
  if (!packet || !(request instanceof Request) || request.url !== url || request.method !== "POST" ||
      request.headers.get("Content-Type") !== "application/json" ||
      ["Origin", "Cookie", "Cf-Access-Jwt-Assertion", "Cf-Access-Client-Id", "Cf-Access-Client-Secret",
        "X-Internal-Token"].some(h => request.headers.has(h))) return;
  const { agent } = selector.parse(props);
  const task = packet.tasks.find(t => t.agent === agent);
  const until = agents.find(a => a.agent === agent)?.expiresAt;
  const token = /^Bearer ([a-zA-Z0-9_.-]{1,4096})$/.exec(request.headers.get("Authorization") ?? "")?.[1];
  if (!task || !token || !until || until <= Date.now()) return;
  const op = command.parse(JSON.parse(await readBounded(request, 1024)));
  if (op.packet !== packet.id || op.revision !== revision || task.id !== op.task ||
      op.digest !== packet.digest || op.digest !== await publicActivitySha256(benchmark) ||
      op.action !== (route.mode === "check" ? "check" : "execute")) return;

  const issuer = "https://oidc.cloudflare.com/accounts/" + packet.account;
  const audience = packetAudience(packet.gateway, revision, packet.id, task.id, op.action);
  if (!keys.has(issuer)) {
    keys.clear();
    keys.set(issuer, createRemoteJWKSet(new URL(issuer + "/.well-known/jwks.json"),
      { timeoutDuration: 5000, cacheMaxAge: 60000 }));
  }
  const { payload, protectedHeader } = await jwtVerify(token, keys.get(issuer)!, {
    algorithms: ["ES256"], issuer, audience, subject: "worker:" + task.worker,
    requiredClaims: ["iat", "nbf", "exp", "jti"], maxTokenAge: 300,
  });
  if (!protectedHeader.kid || payload.execution !== "deployed" || payload.worker_id !== task.worker ||
      payload.preview_id !== undefined || payload.aud !== audience || !z.uuid().safeParse(payload.jti).success ||
      !Number.isSafeInteger(payload.iat) || payload.iat !== payload.nbf || payload.exp !== payload.iat! + 300) return;
  return { agent, op, until: Math.min(until, payload.exp * 1000) };
}

export class AgentGoogle extends WorkerEntrypoint<Settings, { agent: string }> {
  async fetch(request: Request) {
    try {
      if (!configured(this.env)?.policy.packet) return deny();
      return await this.env.PI.getByName(meterName).googlePacket(this.ctx.props, request);
    } catch { return deny(); }
  }
}
