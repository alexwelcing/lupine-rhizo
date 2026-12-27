import { expect, it, vi } from "vitest";
import { DashboardAgent } from "../dashboard/stream";
import { buildStubEnv } from "../testing/envStub";
import { createSqliteD1 } from "../testing/sqliteD1";

it("sends the initial dashboard counts from one ledger read", async ({ onTestFinished }) => {
  const ledger = createSqliteD1();
  onTestFinished(() => ledger.close());
  ledger.exec(`
    CREATE TABLE records (agent_id TEXT);
    INSERT INTO records VALUES ('agent_epsilon_experiment'), ('agent_epsilon_experiment_2'), (NULL);
  `);
  const agent = new DashboardAgent({} as DurableObjectState, buildStubEnv({ LEDGER: ledger.db }));
  const send = vi.fn();
  await agent.sendSnapshot({ send } as unknown as WebSocket);
  expect(send).toHaveBeenCalledTimes(1);
  expect(JSON.parse(send.mock.calls[0][0])).toEqual({
    type: "snapshot", totalRecords: 3, experimentRecords: 1, at: expect.any(String),
  });
  expect(ledger.readQueries()).toHaveLength(1);
});
