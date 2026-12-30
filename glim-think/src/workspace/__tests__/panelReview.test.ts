import { expect, it } from "vitest";
import packet from "../../../pi-cloud/test/fixtures/panel-handoff.json";
import { panelLookup } from "../../../pi-cloud/tools/panelHandoff";
import { agendaAccess } from "../agendaAccess";

// Exercise the CLI fixture and both sides of the private lookup in the
// existing Glim check. No Pi runtime, network or deployment configuration.
it("accepts only the reviewed handoff and requires a separate scope for its input check", async () => {
  const query = await panelLookup(packet);
  if (!query) throw Error("The CLI fixture no longer produces a panel lookup");
  expect(query).toEqual({
    kind: "panel", id: "elastic-cohort-01-v1", attemptSha256: expect.stringMatching(/^[0-9a-f]{64}$/),
  });
  expect(await panelLookup({ ...packet, agent_id: "unexpected" })).toBeUndefined();
  expect(await panelLookup({ ...packet, state: "descriptive_measurement" })).toBeUndefined();

  const archive = {
    kind: "pinned", activityId: "elastic-cohort-01", versions: [{ id: query.id, sha256: "a".repeat(64) }],
  };
  expect(agendaAccess(undefined, query)).toBeUndefined();
  expect(agendaAccess(JSON.stringify({ kind: "indexed" }), query)).toBeUndefined();
  expect(agendaAccess(JSON.stringify(archive), query)).toBeUndefined();
  const scope = JSON.stringify({ ...archive, panelReview: "ag-c11-v1" });
  expect(agendaAccess(scope, query)?.kind).toBe("pinned");
});
