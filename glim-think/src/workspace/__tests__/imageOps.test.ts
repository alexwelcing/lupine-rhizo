import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { buildStubEnv } from "../../testing/envStub";
import { createSqliteD1 } from "../../testing/sqliteD1";
import { modelOps } from "../modelOps";

let ledger: ReturnType<typeof createSqliteD1>;
let env: ReturnType<typeof buildStubEnv>;
const request = vi.fn();
beforeEach(() => {
  vi.stubGlobal("fetch", request.mockReset());
  ledger = createSqliteD1();
  ledger.exec("CREATE TABLE claims (agent_id TEXT, claim_type TEXT, claim_data TEXT, created_at TEXT)");
  env = buildStubEnv({
    LEDGER: ledger.db, OPENAI_API_KEY: undefined, OPENAI_IMAGE_MODEL: "gpt-image-test",
    RHIZO_PI_API_KEY: "private-text",
    RHIZO_PI_MODELS: JSON.stringify({ providers: { rhizo: {
      api: "openai-completions", baseUrl: "https://example.org/v1",
      apiKey: "$RHIZO_PI_API_KEY", models: [{ id: "text" }],
    } } }),
  });
});
afterEach(() => {
  ledger.close();
  vi.unstubAllGlobals();
  expect(request).not.toHaveBeenCalled();
});

async function inspect() {
  const response = await modelOps(env, new Request("https://example.org/workspace/model-ops"));
  expect(response.status).toBe(200);
  expect(response.headers.get("Cache-Control")).toMatch(/private, no-store/);
  const data = await response.json();
  expect(JSON.stringify(data)).not.toContain("private");
  return data;
}

it("keeps direct image configuration independent from Pi without initializing media storage", async () => {
  expect(await inspect()).toMatchObject({
    mode: "pi", configured: true, image: { configured: false, model: "gpt-image-test", dailyRenderer: "lattice", latest: null },
  });
  env.OPENAI_API_KEY = "private-image";
  expect(await inspect()).toMatchObject({ image: { configured: true, latest: null } });
  env.OPENAI_IMAGE_MODEL = "private-invalid";
  expect(await inspect()).toMatchObject({ image: { configured: false, model: null } });
  expect(ledger.ddlQueries().filter(q => q.sql.includes("daily_vignettes"))).toEqual([]);
});

it("separates historical daily attempts from custom renders and never exposes legacy errors", async () => {
  ledger.exec(`CREATE TABLE daily_vignettes(date_key TEXT, status TEXT, r2_key TEXT, error TEXT);
    INSERT INTO daily_vignettes VALUES
      ('2026-04-02','complete','private.mp4',NULL),
      ('2026-04-03','failed',NULL,'private historical details'),
      ('2026-04-04-custom','complete','private.gif',NULL)`);
  expect(await inspect()).toMatchObject({
    image: { latest: { date: "2026-04-03", status: "failed", reason: "generation" } },
  });
  ledger.exec("INSERT INTO daily_vignettes VALUES ('2026-04-04','complete',NULL,NULL)");
  expect(await inspect()).toMatchObject({ image: { latest: { status: "missing_artifact" } } });
  ledger.exec("ALTER TABLE daily_vignettes RENAME COLUMN error TO unavailable");
  expect(await inspect()).toMatchObject({ image: { latest: { status: "unavailable" } } });
  expect(ledger.businessWrites()).toEqual([]);
});
