#!/home/alex/.local/bin/node
/**
 * Reliable detached job runner for Colab Extension GPU VM:
 * - Stages script via /api/contents (pure HTTP REST)
 * - Launches detached via /colab/tty AFTER verifying live shell prompt (no 350ms race, no `exit` shell teardown)
 * - Polls /tmp/<job>.log and /tmp/<job>.rc via pure stateless HTTP REST (/api/contents), streaming incremental log deltas,
 *   absorbing transient HTTP hiccups, and keeping Colab runtime last_activity warm!
 */
import crypto from 'node:crypto';
import { pathToFileURL } from 'node:url';

// colab-gpu is an extensionless ESM file; Node needs an .mjs path to import it. Create once (git-excluded):
//   ln -sf ~/.local/bin/colab-gpu python/scripts/colab_gpu_lib.mjs
const libUrl = process.env.COLAB_GPU_LIB
  ? pathToFileURL(process.env.COLAB_GPU_LIB).href
  : new URL('./colab_gpu_lib.mjs', import.meta.url).href;
const colabMod = await import(libUrl);
const { ColabGpuClient, COLAB_HEADERS, MinimalWebSocket } = colabMod;

const cmdArg = process.argv.slice(2).join(' ');
if (!cmdArg) {
  console.error('Usage: colab_run_reliable.mjs "<bash script or command>"');
  process.exit(2);
}

const client = new ColabGpuClient();
const session = await client.ensureActiveSession({ forceRefresh: true });
const jobId = crypto.randomUUID().replace(/-/g, '').slice(0, 10);
const shApi = `tmp/rjob_${jobId}.sh`;
const logApi = `tmp/rjob_${jobId}.log`;
const rcApi = `tmp/rjob_${jobId}.rc`;

const payloadScript = [
  '#!/usr/bin/env bash',
  'cd /content || exit 1',
  cmdArg,
  'rc=$?',
  `printf '%d\\n' "$rc" > /${rcApi}.tmp && mv /${rcApi}.tmp /${rcApi}`,
  'exit "$rc"',
].join('\n');

const putRes = await client.proxyFetch(`/api/contents/${shApi}`, {
  method: 'PUT',
  headers: { 'Content-Type': 'application/json' },
  body: JSON.stringify({
    type: 'file',
    format: 'base64',
    content: Buffer.from(payloadScript, 'utf8').toString('base64'),
  }),
});
if (!putRes.ok) {
  throw new Error(`Failed staging /${shApi}: ${putRes.status} ${await putRes.text()}`);
}

const wsUrl = new URL('/colab/tty', session.baseUrl);
wsUrl.protocol = wsUrl.protocol === 'https:' ? 'wss:' : 'ws:';

await new Promise((resolve, reject) => {
  const ws = new MinimalWebSocket(wsUrl.toString(), {
    headers: { ...COLAB_HEADERS, 'X-Colab-Runtime-Proxy-Token': session.proxyToken },
  });
  let buf = '';
  let sentLaunch = false;
  let settled = false;
  let nudgeTimer = null;

  const done = (err) => {
    if (settled) return;
    settled = true;
    if (nudgeTimer) clearInterval(nudgeTimer);
    try { ws.close(); } catch {}
    if (err) reject(err);
    else resolve();
  };

  ws.addEventListener('open', () => {
    ws.send(JSON.stringify({ cols: 180, rows: 40 }));
    ws.send(JSON.stringify({ data: '\x03\necho __PROMPT_READY__\n' }));
    nudgeTimer = setInterval(() => {
      if (!sentLaunch) {
        ws.send(JSON.stringify({ data: '\necho __PROMPT_READY__\n' }));
      }
    }, 1500);
  });

  ws.addEventListener('message', (ev) => {
    try {
      const raw = typeof ev.data === 'string' ? ev.data : Buffer.from(ev.data).toString('utf8');
      const msg = JSON.parse(raw);
      if (typeof msg.data !== 'string') return;
      buf += msg.data;
      if (!sentLaunch && buf.includes('__PROMPT_READY__\r\n')) {
        sentLaunch = true;
        buf = '';
        ws.send(
          JSON.stringify({
            data: `nohup bash /${shApi} > /${logApi} 2>&1 < /dev/null & echo __STARTED_${jobId}__\n`,
          }),
        );
      } else if (sentLaunch && buf.includes(`__STARTED_${jobId}__\r\n`)) {
        done(null);
      }
    } catch {}
  });

  ws.addEventListener('error', (e) => done(new Error(e?.message || 'WS error')));
  setTimeout(() => done(new Error('Timeout waiting for TTY launch handshake')), 18000);
});

let printedLen = 0;
let pollCount = 0;
async function readRemoteText(apiPath) {
  try {
    const res = await client.proxyFetch(`/api/contents/${apiPath}?format=text&type=file`);
    if (res.status === 404 || !res.ok) return null;
    const data = await res.json();
    return typeof data.content === 'string' ? data.content : null;
  } catch {
    return null;
  }
}

while (true) {
  pollCount++;
  if (pollCount % 20 === 0) {
    await client.getRuntimeResources().catch(() => {});
  }
  const logTxt = await readRemoteText(logApi);
  if (logTxt && logTxt.length > printedLen) {
    process.stdout.write(logTxt.slice(printedLen));
    printedLen = logTxt.length;
  }
  const rcTxt = await readRemoteText(rcApi);
  if (rcTxt !== null) {
    const finalLog = await readRemoteText(logApi);
    if (finalLog && finalLog.length > printedLen) {
      process.stdout.write(finalLog.slice(printedLen));
      printedLen = finalLog.length;
    }
    for (const p of [shApi, logApi, rcApi]) {
      await client.proxyFetch(`/api/contents/${p}`, { method: 'DELETE' }).catch(() => {});
    }
    const code = Number.parseInt(rcTxt.trim(), 10);
    process.exit(Number.isNaN(code) ? 1 : code);
  }
  await new Promise((r) => setTimeout(r, 3000));
}
