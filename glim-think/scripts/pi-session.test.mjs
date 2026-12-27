import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { access, readFile, stat } from "node:fs/promises";
import { join } from "node:path";
import test from "node:test";
import { session } from "./pi-session.mjs";

const origin = "https://worker.example";
const models = [{ id: "@cf/primary" }, { id: "@cf/judge" }];

for (const client of ["pi", "roam"]) {
  test(client + " pairs only the local digest, authenticates discovery and cleans up", async () => {
    let code, home, called = 0;
    const approve = async (...display) => {
      assert.equal(display.length, 2);
      assert.equal(display[0], origin + "/workspace/model-console");
      code = display[1];
      assert.match(code, new RegExp("^" + client + "-[0-9a-f]{64}$"));
    };
    const request = async (url, init) => {
      assert.ok(code);
      assert.equal(url, origin + "/pi/v1/models");
      assert.equal(init.redirect, "error");
      assert.ok(init.signal instanceof AbortSignal);
      const auth = init.headers.Authorization;
      assert.match(auth, new RegExp("^Bearer rhz_" + client + "_[0-9a-f]{64}$"));
      assert.equal(code, client + "-" + createHash("sha256").update(auth.slice(7)).digest("hex"));
      return Response.json({ object: "list", data: models.map(m => ({
        ...m, apiKey: "!command", baseUrl: "https://untrusted.example", headers: { private: "abc" },
      })) });
    };
    const launch = async (bin, args, { cwd, env, shell }) => {
      called++;
      home = env.HOME;
      assert.equal(shell, false);
      assert.equal(cwd, join(home, client));
      assert.deepEqual(Object.keys(env).filter(k => ![
        "TERM", "LANG", "PATH", "HOME", "PI_CODING_AGENT_DIR", "RHIZO_PI_API_KEY",
      ].includes(k)), []);
      const file = join(cwd, "models.json");
      const data = await readFile(file, "utf8");
      assert.ok(!data.includes(env.RHIZO_PI_API_KEY) && !args.join(" ").includes(env.RHIZO_PI_API_KEY));
      assert.equal(code, client + "-" + createHash("sha256").update(env.RHIZO_PI_API_KEY).digest("hex"));
      assert.equal((await stat(home)).mode & 0o077, 0);
      assert.equal((await stat(file)).mode & 0o077, 0);
      const apiKey = client === "pi" ? "$RHIZO_PI_API_KEY" : "!/usr/bin/printenv RHIZO_PI_API_KEY";
      assert.deepEqual(JSON.parse(data), { providers: { rhizo: {
        api: "openai-completions", baseUrl: origin + "/pi/v1", apiKey, models,
      } } });
      if (client === "pi") {
        assert.equal(bin, "pi");
        assert.equal(env.PI_CODING_AGENT_DIR, cwd);
        assert.deepEqual(args.slice(0, 4), ["--provider", "rhizo", "--model", models[0].id]);
        for (const flag of ["--no-extensions", "--no-session", "--no-mcp", "--no-tools", "--no-approve", "--offline"]) {
          assert.ok(args.includes(flag));
        }
      } else {
        assert.equal(bin, "pi-roam");
        const { plugins } = JSON.parse(await readFile(join(cwd, "pi.json"), "utf8"));
        for (const id of ["pi.tools", "pi.terminals", "pi.mcp", "pi.ssh", "pi.ports", "pi.radius", "pi.prompt"]) {
          assert.ok(plugins.off.includes(id));
        }
        assert.deepEqual(args, ["server", "--dir", cwd, "--host", "127.0.0.1", "--port", "0"]);
      }
    };
    await session(client, origin + "/", approve, { request, launch });
    assert.equal(called, 1);
    await assert.rejects(access(home), { code: "ENOENT" });
  });
}

test("invalid client, non-HTTPS or non-origin input cannot prompt or make a request", async () => {
  for (const invalid of ["http://worker.example", origin + "/path", origin + "?query", origin + "#",
    "https://user@worker.example", "not a URL", origin + "/../"]) {
    await assert.rejects(session("pi", invalid, assert.fail, { request: assert.fail }), /HTTPS Worker origin/);
  }
  await assert.rejects(session("pi --approve", origin, assert.fail), /Unknown client/);
});

test("denial or malformed models cannot start either client", async () => {
  for (const response of [
    new Response(null, { status: 401 }), Response.redirect(origin), new Response("<html>"),
    Response.json({ data: models }),
    ...[[], [models[0]], [models[0], models[0]], [models[0], { id: "--tool" }], [null, null]]
      .map(data => Response.json({ object: "list", data })),
  ]) {
    await assert.rejects(session("roam", origin, async () => {}, {
      request: async () => response, launch: assert.fail,
    }), /Session unavailable|Unexpected model list/);
  }
});

test("a startup error leaves no session directory", async () => {
  let directory;
  await assert.rejects(session("pi", origin, async () => {}, {
    request: async () => Response.json({ object: "list", data: models }),
    launch: async (_bin, _args, { env }) => { directory = env.HOME; throw new Error("launch failed"); },
  }), /launch failed/);
  await assert.rejects(access(directory), { code: "ENOENT" });
});
