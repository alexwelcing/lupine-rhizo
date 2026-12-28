import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { link, mkdir, mkdtemp, readFile, readdir, rename, rm, stat, symlink, truncate, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import test from "node:test";
import { restore, save } from "./checkpoint.mjs";

const worker = "workers/10000000-0000-7000-8000-000000000001";
const vault = "pi.secrets.encrypted-value-store:pi.secrets.encrypted-values";
const sources = "pi.plugin-state.store:pi.plugin-state.sources";
const records = "pi.plugin-state.store:pi.plugin-state.source-records";
const entries = "pi.harness.durable:entries";
const store = (root, path) => join(root, path, "store.sqlite");

async function fixture(t, withWorker = true) {
  const parent = await mkdtemp(join(tmpdir(), "roam-check-"));
  t.after(() => rm(parent, { recursive: true, force: true }));
  const root = join(parent, "data");
  for (const path of withWorker ? ["server", worker] : ["server"]) {
    await mkdir(join(root, path), { recursive: true, mode: 0o700 });
    const db = new DatabaseSync(store(root, path));
    db.exec("PRAGMA journal_mode=WAL; CREATE TABLE chord_store_schema(v INTEGER)");
    if (path === "server") {
      for (const name of [vault, sources, records, "pi.things.store:pi.things.invites", "pi.providers.model-providers:pi.providers.configs", "pi.things.store:pi.things.workspaces"]) {
        db.exec(`CREATE TABLE "${name}"(v TEXT)`);
      }
    } else {
      db.exec(`CREATE TABLE "${entries}"(v TEXT); INSERT INTO "${entries}" VALUES ('sample turn')`);
    }
    db.close();
  }
  return { parent, root, target: join(parent, "restored") };
}

test("round trip keeps private Roam stores only", async t => {
  const { root, target } = await fixture(t);
  for (const path of ["pi.json", "models.json", "login", "server/search.sqlite", "server/log", worker + "/lock"]) {
    await writeFile(join(root, path), "excluded");
  }
  await mkdir(join(root, "plugins"));
  await writeFile(join(root, "plugins/server.ts"), "excluded");
  const bytes = await save(root);
  assert.ok(Buffer.isBuffer(bytes) && !bytes.includes("excluded"));
  await mkdir(target, { mode: 0o700 });
  await restore(target, bytes);
  assert.deepEqual(await save(target), bytes);
  assert.deepEqual((await readdir(target)).sort(), ["server", "workers"]);
  for (const path of ["server", worker]) {
    assert.deepEqual(await readdir(join(target, path)), ["store.sqlite"]);
    assert.equal((await stat(join(target, path))).mode & 0o777, 0o700);
    assert.equal((await stat(store(target, path))).mode & 0o777, 0o600);
    assert.deepEqual(await readFile(store(target, path)), await readFile(store(root, path)));
  }
  const db = new DatabaseSync(store(target, worker), { readOnly: true });
  assert.equal(db.prepare(`SELECT v FROM "${entries}"`).get().v, "sample turn");
  db.close();
  await assert.rejects(restore(target, bytes));
});

test("fresh server can have no session workers", async t => {
  const { root, target } = await fixture(t, false);
  await restore(target, await save(root));
  assert.deepEqual(await readdir(target), ["server"]);
});

test("reject missing, oversized, and unclean stores", async t => {
  const { root } = await fixture(t);
  for (const [path, suffix] of [["server", "-wal"], [worker, "-shm"], [worker, "-journal"]]) {
    const sidecar = store(root, path) + suffix;
    await writeFile(sidecar, "");
    await assert.rejects(save(root));
    await rm(sidecar);
  }
  await truncate(store(root, worker), 16 * 1024 * 1024);
  await assert.rejects(save(root));
  await rm(store(root, worker));
  await assert.rejects(save(root));
});

test("reject links in paths or destination", async t => {
  const { root, parent, target } = await fixture(t);
  const bytes = await save(root);
  await symlink(root, target);
  await assert.rejects(restore(target, bytes));
  await assert.rejects(restore(join(target, "new"), bytes));
  await assert.rejects(save(target));
  await link(store(root, worker), join(parent, "other"));
  await assert.rejects(save(root));
  await rm(join(parent, "other"));
  await rename(store(root, worker), join(parent, "other"));
  await symlink(join(parent, "other"), store(root, worker));
  await assert.rejects(save(root));
  await rm(store(root, worker));
  await rename(join(parent, "other"), store(root, worker));
  await rename(join(root, worker), join(parent, "outside"));
  await symlink(join(parent, "outside"), join(root, worker));
  await assert.rejects(save(root));
});

test("refuse vault entries and installed plugin sources", async t => {
  const { root } = await fixture(t);
  for (const name of [vault, sources, records]) {
    const db = new DatabaseSync(store(root, "server"));
    db.exec(`INSERT INTO "${name}" VALUES ('unexpected')`);
    db.close();
    await assert.rejects(save(root));
    const clean = new DatabaseSync(store(root, "server"));
    clean.exec(`DELETE FROM "${name}"`);
    clean.close();
  }
});

test("verify the complete envelope and all databases before writing", async t => {
  const { root, target } = await fixture(t);
  const bytes = await save(root);
  const end = bytes.indexOf(10);
  const { files } = JSON.parse(bytes.toString("utf8", 0, end));
  const content = bytes.subarray(end + 1, -32);
  function forge(files, data = content, version = 1) {
    const body = Buffer.concat([Buffer.from(JSON.stringify({ version, files }) + "\n"), data]);
    return Buffer.concat([body, createHash("sha256").update(body).digest()]);
  }
  const corrupted = Buffer.from(content);
  corrupted[files[0].size] = 0;
  const invalid = [bytes.subarray(0, -1), Buffer.alloc(16 * 1024 * 1024 + 1),
    forge(files, content, 2), forge(files, corrupted), forge(files, Buffer.concat([content, Buffer.alloc(1)])),
    forge(files.slice(1)), forge([...files, files[1]]), forge(Array(65).fill(files[0])),
    forge([files[0], { ...files[1], size: -1 }])];
  for (const path of ["../escape", "/server/store.sqlite", "plugins/test", "models.json",
    "workers/../store.sqlite", worker + "/store.sqlite-wal", worker + "/store.sqlite\0"]) {
    invalid.push(forge([files[0], { ...files[1], path }]));
  }
  for (const candidate of invalid) await assert.rejects(restore(target, candidate));
  await assert.rejects(stat(target), { code: "ENOENT" });
});
