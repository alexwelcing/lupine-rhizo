// One private, non-scheduled Workflow per agent. Never mount this on an HTTP
// route or share its OIDC binding. Assignment comes from the reviewed version,
// never the invocation, model, notebook or previous Workflow step.
import { WorkflowEntrypoint, type WorkflowEvent, type WorkflowStep } from "cloudflare:workers";
import { z } from "zod";

const assignment = z.strictObject({
  action: z.enum(["check", "execute"]), provider: z.literal("google-vertex"), model: z.literal("gemini-3.1-flash-lite"),
  packet: z.uuidv4(), task: z.uuidv4(), revision: z.int().positive(),
  agenda: z.literal("agenda:verification:ni:now"), digest: z.string().regex(/^[a-f0-9]{64}$/),
});
type Environment = {
  ASSIGNMENT: string;
  PACKET_GATE: Fetcher;
  PACKET_IDENTITY: OidcTokenBinding;
};
const decline = () => Error("Packet stopped");

export class GooglePacket extends WorkflowEntrypoint<Environment, Record<string, never>> {
  async run(event: WorkflowEvent<Record<string, never>>, step: WorkflowStep) {
    let job;
    try {
      job = assignment.parse(JSON.parse(this.env.ASSIGNMENT));
      if (event.schedule || event.instanceId !== job.task || !z.strictObject({}).safeParse(event.payload).success)
        throw decline();
    } catch { throw decline(); }
    const command = job;
    return step.do("review public benchmark", { retries: { limit: 0, delay: "1 second" }, timeout: "60 seconds" },
      async () => {
        try {
          const token = await this.env.PACKET_IDENTITY.getToken();
          const response = await this.env.PACKET_GATE.fetch("https://rhizo.internal/google/packet", {
            method: "POST", headers: { "Content-Type": "application/json", Authorization: "Bearer " + token },
            body: JSON.stringify(command), redirect: "manual",
          });
          if (response.status !== 200) throw decline();
          const result = await response.json<Record<string, unknown>>();
          if (Object.entries(command).some(([k, v]) => result[k] !== v)) throw decline();
          const agent = z.string().regex(/^[a-z][a-z0-9-]{0,31}$/).parse(result.agent);
          if (command.action === "check" && result.kind === "dry-run" && result.attempts === 0 && result.micros === 0)
            return { ...command, agent, kind: "dry-run", attempts: 0, micros: 0 };
          if (command.action === "execute" && result.kind === "model-advice")
            return { ...command, agent, kind: "model-advice", content: z.string().min(1).max(32768).parse(result.content) };
          throw decline();
        } catch { throw decline(); }
      });
  }
}
