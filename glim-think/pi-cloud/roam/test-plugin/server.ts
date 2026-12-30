// Loaded only in a fresh, disposable Roam test instance. No browser or login is needed.
import { closeSync, ftruncateSync, openSync, writeSync } from "node:fs";
import { setTimeout as wait } from "node:timers/promises";
import { contribute, defineFacet, plugin, sessionOf, until, withAbortSignal } from "@earendil-works/pi-roam/v1";
import { COMPATIBLE_NAME, SessionModels } from "@earendil-works/pi-roam/v1/providers";
import { CodemodeKind } from "@earendil-works/pi-roam/v1/harness";
import { ContextToolsKind, CONTEXT_SWITCHES } from "@earendil-works/pi-roam/v1/context";
import { makeThing, makeWorkspace, Things } from "@earendil-works/pi-roam/v1/server";
import { SessionControl, SessionWorkspace } from "@earendil-works/pi-roam/v1/sessions";

const check = plugin("rhizo.check");
const primary = "@cf/deepseek-ai/deepseek-v4.1-flash-1214";
const title = "Rhizo connection check";

export default defineFacet(host => {
  contribute(host, check.id("check"), self => {
    self.onLive(async ctx => {
      // Claim this check once, even if Roam reloads the plugin or restarts.
      let file: number;
      try {
        file = openSync("/tmp/rhizo-result", "wx", 0o600);
      } catch {
        return;
      }
      const report = (status: string) => {
        ftruncateSync(file, 0);
        writeSync(file, status + "\n", 0);
      };
      try {
        report("started");
        const things = await ctx.get(Things, {});
        const workspace = await things.pi({}, ctx);
        const person = await things.owner({}, ctx);
        const available = await ctx.get(SessionModels, { workspace, agents: "new" });
        // At startup the models.json provider can arrive after the first empty list.
        const waiting = withAbortSignal(AbortSignal.timeout(15_000), ctx);
        await until(available.providers, ids => ids.length > 0, waiting);
        await until(available.complete, ready => ready, waiting);
        if (!available.list) return report("profile mismatch");
        const rows = await available.list({}, ctx);
        const google = rows.find(r => r.name === "rhizo-google");
        const row = google ?? rows[0];
        const offered = row?.models.find(m => m.model === (google ? "gemini-3.1-flash-lite" : primary));
        if (rows.length !== (google ? 2 : 1) || !rows.some(r => r.name === "rhizo") ||
            row.providerName !== COMPATIBLE_NAME || !offered) {
          return report("profile mismatch");
        }
        const by = { kind: "person", person } as const;
        const created = await makeWorkspace(things, SessionWorkspace, {
          workspace, name: title, by,
          input: {
            model: { provider: row.provider, model: offered.model, thinking: "off" },
            shared: false, location: null,
          },
        }, ctx);
        // Override inherited code execution and handoff before the first message.
        await makeThing(things, CodemodeKind, {
          workspace: created.workspace, by, name: "Code mode", input: { enabled: false, disabled: ["manage"] },
        }, ctx);
        await makeThing(things, ContextToolsKind, {
          workspace: created.workspace, by, name: "Context tools", input: { disabled: [...CONTEXT_SWITCHES] },
        }, ctx);
        const channel = await ctx.get(SessionControl, { session: sessionOf(created.workspace) });
        await channel.send({
          text: google ? "RHIZO-GOOGLE-V1 00000000-0000-4000-8000-000000000001\nReply RHIZOONLINE\nEND-RHIZO-GOOGLE" :
            "Do not use tools. Reply with the single word RHIZOONLINE and no other text.",
          author: { kind: "plugin", plugin: check.name, name: title },
          requestId: "rhizo-connection-check",
        }, ctx);
        report("sent");
        for (let i = 0; i < 75; i++) {
          await wait(800);
          const reply = await channel.answer({ entries: 6 }, ctx);
          const answer = reply.answers.at(-1);
          if (answer) {
            const ok = answer.author?.kind === "plugin" && answer.author.plugin === check.name &&
              /^RHIZOONLINE[.!]?$/i.test(answer.text.trim());
            return report(ok ? "Roam confirmed RHIZOONLINE" : "unexpected reply");
          }
          if (i > 8 && reply.state === "idle") return report("no answer");
        }
        report("timeout");
      } catch {
        report("check failed");
      } finally {
        closeSync(file);
      }
    });
  });
});
