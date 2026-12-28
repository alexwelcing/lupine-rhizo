// Pi Roam 1.12, after the server and its workers have exited cleanly. The
// supervisor has exclusive use of this private directory until it starts Roam.
import { createHash } from "node:crypto";
import { constants, lstat, mkdir, open, opendir, readdir, realpath, writeFile } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { DatabaseSync } from "node:sqlite";

const LIMIT = 16 * 1024 * 1024;
const FILES = 64;
const SERVER = "server/store.sqlite";
const WORKER = /^workers\/[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}\/store\.sqlite$/;
const digest = bytes => createHash("sha256").update(bytes).digest();
const manifest = files => Buffer.from(JSON.stringify({ version: 1, files }) + "\n");

function check(condition) {
  if (!condition) throw Error("Unsafe or incomplete Roam checkpoint");
}

// Validate a detached copy. A closed WAL database can still have WAL mode
// recorded in its header. In-memory SQLite needs rollback mode to inspect it.
// The stored bytes remain unchanged. Never open a live store to checkpoint it.
function validate(bytes, server) {
  check(bytes.length >= 4096 && bytes.toString("latin1", 0, 16) === "SQLite format 3\0");
  check(bytes.readUInt16BE(16) === 4096 && bytes.readUInt32BE(28) * 4096 === bytes.length);
  check(bytes[18] === bytes[19] && [1, 2].includes(bytes[18]));
  const copy = Buffer.from(bytes);
  copy[18] = copy[19] = 1;
  const db = new DatabaseSync(":memory:");
  try {
    db.enableDefensive(true);
    db.deserialize(copy);
    db.exec("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON");
    check(!db.prepare(`SELECT 1 FROM sqlite_schema WHERE type IN ('trigger','view')
      OR sql LIKE 'CREATE VIRTUAL%' LIMIT 1`).get());
    check(db.prepare("PRAGMA quick_check(1)").get().quick_check === "ok");
    const table = db.prepare("SELECT 1 FROM sqlite_schema WHERE type='table' AND name=?");
    check(table.get("chord_store_schema"));
    check(table.get(server ? "pi.things.store:pi.things.workspaces" : "pi.harness.durable:entries"));
    if (server) {
      // The binding-only profile never needs vault credentials or installed
      // plugin sources. Refuse unexpected state instead of rewriting Chord.
      for (const name of [
        "pi.things.store:pi.things.invites",
        "pi.providers.model-providers:pi.providers.configs",
        "pi.secrets.encrypted-value-store:pi.secrets.encrypted-values",
        "pi.plugin-state.store:pi.plugin-state.sources",
        "pi.plugin-state.store:pi.plugin-state.source-records",
      ]) check(table.get(name) && !db.prepare(`SELECT 1 FROM "${name}" LIMIT 1`).get());
    }
  } finally {
    db.close();
  }
}

async function directory(path) {
  const stat = await lstat(path);
  check(stat.isDirectory() && await realpath(path) === resolve(path));
}

async function exists(path) {
  try {
    await lstat(path);
    return true;
  } catch (error) {
    if (error.code !== "ENOENT") throw error;
    return false;
  }
}

async function readStore(root, path, remaining) {
  const file = join(root, path);
  await directory(dirname(file));
  for (const suffix of ["-wal", "-shm", "-journal"]) {
    check(!await exists(file + suffix));
  }
  const handle = await open(file, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK);
  try {
    const stat = await handle.stat();
    check(stat.isFile() && stat.nlink === 1 && stat.size <= remaining);
    const bytes = await handle.readFile();
    check(bytes.length === stat.size);
    validate(bytes, path === SERVER);
    return bytes;
  } finally {
    await handle.close();
  }
}

export async function save(root) {
  await directory(root);
  const workers = join(root, "workers");
  const paths = [SERVER];
  if (await exists(workers)) {
    await directory(workers);
    for await (const entry of await opendir(workers)) {
      const path = `workers/${entry.name}/store.sqlite`;
      check(paths.length < FILES && entry.isDirectory() && WORKER.test(path));
      paths.push(path);
    }
  }
  const stores = [], files = [];
  let remaining = LIMIT - 32;
  for (const path of paths.sort()) {
    const bytes = await readStore(root, path, remaining);
    remaining -= bytes.length;
    stores.push(bytes);
    files.push({ path, size: bytes.length });
  }
  const header = manifest(files);
  check(header.length <= remaining);
  // Checksum guards transport corruption. Only the authenticated control
  // channel and the dedicated private object may supply a checkpoint.
  const body = Buffer.concat([header, ...stores]);
  return Buffer.concat([body, digest(body)]);
}

export async function restore(root, bytes) {
  check(Buffer.isBuffer(bytes) && bytes.length > 32 && bytes.length <= LIMIT);
  const body = Buffer.from(bytes.subarray(0, -32));
  check(digest(body).equals(bytes.subarray(-32)));
  const end = body.indexOf(10);
  check(end > 0 && end < 8192);
  const { files } = JSON.parse(body.toString("utf8", 0, end));
  check(Array.isArray(files) && files.length && files.length <= FILES);
  const entries = files.map(({ path, size }) => ({ path, size }));
  check(body.subarray(0, end + 1).equals(manifest(entries)));
  let offset = end + 1;
  for (const [index, entry] of entries.entries()) {
    const { path, size } = entry;
    check(typeof path === "string" && (index === 0 ? path === SERVER :
      WORKER.test(path) && path > entries[index - 1].path));
    check(Number.isSafeInteger(size) && size > 0 && size <= body.length - offset);
    entry.bytes = body.subarray(offset, offset + size);
    validate(entry.bytes, index === 0);
    offset += size;
  }
  check(offset === body.length);

  // Never merge state or follow paths from a previous installation.
  await directory(dirname(resolve(root)));
  if (!await exists(root)) await mkdir(root, { mode: 0o700 });
  await directory(root);
  check(((await lstat(root)).mode & 0o077) === 0 && !(await readdir(root)).length);
  if (entries.length > 1) await mkdir(join(root, "workers"), { mode: 0o700 });
  for (const { path, bytes } of entries) {
    const file = join(root, path);
    await mkdir(dirname(file), { mode: 0o700 });
    await writeFile(file, bytes, { mode: 0o600, flag: "wx" });
  }
}
