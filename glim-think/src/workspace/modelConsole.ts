/** Static shell. The authenticated workspace handler supplies the CSP nonce. */
export function modelConsoleHtml(): string {
  return String.raw`<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="referrer" content="no-referrer">
<title>Model operations · Rhizo</title>
<style>
:root{--paper:#f8f7f0;--ink:#191d22;--muted:#59605f;--rule:#cdcec5;--blue:#183dc5;--ok:#006341;--bad:#a53216;--mono:ui-monospace,SFMono-Regular,Consolas,"Liberation Mono",monospace}
*{box-sizing:border-box}
body{margin:0;background:var(--paper);color:var(--ink);font:15px/1.45 system-ui,sans-serif;overflow-wrap:anywhere}
main,header{width:min(1140px,91%);margin:auto}
header,.row,nav,.actions,.check{display:flex;align-items:center;justify-content:space-between;gap:12px;flex-wrap:wrap}
header{padding:18px 0;border-bottom:1px solid var(--ink)}
a{color:inherit;text-underline-offset:4px}
a:hover{color:var(--blue)}
.brand{display:flex;align-items:center;gap:9px;font:bold 23px/1 Georgia,serif;letter-spacing:-.05em}
.brand svg{color:var(--blue)}
.kicker,dt,.role,th{font:600 11px/1.4 var(--mono);text-transform:uppercase;letter-spacing:.085em}
h1,h2,p,dl,dd{margin:0}
h1,h2{font:normal clamp(40px,6vw,70px)/1.06 Georgia,serif;letter-spacing:-.052em}
h2{font-size:30px;letter-spacing:-.036em}
h3{font-size:15px;margin:24px 0 8px}
.subtle,dt,.role,th{color:var(--muted)}
.subtle,small{font-size:13px}
button{background:none;padding:10px 16px;font:600 14px/1.4 system-ui;border:1px solid var(--ink);border-radius:3px;color:inherit;cursor:pointer}
button:hover:enabled,.cta{background:var(--ink);color:white}
.cta:hover:enabled{background:var(--blue);border-color:var(--blue)}
button:disabled{opacity:.48;cursor:default}
:focus-visible,.profile:has(:focus-visible){outline:3px solid #ab5e00;outline-offset:3px}
.intro{padding:38px 0 26px;align-items:flex-end}
.intro .kicker{color:var(--blue);margin-bottom:8px}
#stamp{font:12px/1.5 var(--mono);text-align:right}
#problem,.bad{color:var(--bad)}
.good{color:var(--ok)}
#problem:not(:empty){margin-bottom:18px}
#config{display:grid;grid-template-columns:1fr 1.5fr 1.5fr 1.3fr;border-top:2px solid;border-bottom:1px solid var(--rule)}
#config div{padding:16px 12px 16px 0}
dd{font:600 14px/1.45 var(--mono);margin-top:6px}
section{margin:36px 0 0}
section>.row{margin-bottom:16px}
#route{display:grid;grid-template-columns:minmax(240px,36%) 16% minmax(0,1fr);align-items:stretch;border-block:1px solid var(--ink)}
#profiles{display:grid;grid-auto-rows:1fr}
.profile{display:flex;align-items:center;gap:12px;padding:10px 12px 10px 6px;line-height:1.35;cursor:pointer;border-bottom:1px solid var(--rule)}
.profile:last-child{border:0}
.profile input{margin:0;accent-color:var(--blue);flex:none;width:16px;height:16px}
.profile .role{margin-left:auto;font-size:10px;flex:none}
.profile:has(:checked){background:#e4e9ff;color:#0e2eaa;font-weight:650}
.profile:hover{background:#ebede5}
#links{background:radial-gradient(#ccd0d9 .9px,transparent 1px) 50% 50% / 10px 10px;position:relative}
#links svg{position:absolute;inset:0;width:100%;height:100%;overflow:visible}
#target{background:var(--blue);color:#fff;display:flex;flex-direction:column;justify-content:center;padding:clamp(24px,4vw,48px);gap:14px;min-height:250px}
#target .kicker{color:#e0e7ff}
#destination{font:normal clamp(24px,3vw,38px)/1.15 var(--mono);letter-spacing:-.055em}
#routeState{border-top:1px solid #ffffff70;padding-top:12px}
#observed{color:#e0e7ff;font-size:14px}
.columns{display:grid;grid-template-columns:minmax(0,1.16fr) minmax(0,1fr);gap:5%;padding-bottom:60px}
.columns section{padding-top:18px;border-top:2px solid}
.columns .row{margin-bottom:10px}
.check{margin:16px 0}
.check p{flex:1;min-width:130px}
#outcome:not(:empty){font-weight:600;padding-bottom:10px}
table{border-collapse:collapse;text-align:left;width:100%;font-size:13px;font-variant-numeric:tabular-nums}
th,td{border-bottom:1px solid var(--rule);padding:10px 6px 10px 0;vertical-align:top}
td:first-child{font:13px/1.45 var(--mono)}
td:last-child,th:last-child{text-align:right;padding-right:0;white-space:nowrap}
td small{display:block;font:12px/1.5 var(--mono);color:var(--muted)}
#history{max-height:420px;overflow:auto}
#history table{table-layout:fixed}
#history th:first-child{width:45%}
#history th:last-child{width:24%}
.meter{display:block;height:9px;background:#dedfd8;margin:6px 0}
.meter span{display:block;height:100%;background:var(--blue)}
#scores{margin:18px 0}
.score{margin:14px 0}
.score .row{font:13px/1.5 var(--mono);gap:6px}
.score b{flex:1;min-width:100px}
.empty{font-size:14px;padding:16px 0;border-block:1px dashed var(--rule);color:var(--muted)}
details{padding:12px 0;color:var(--muted);font-size:14px}
summary{cursor:pointer;color:var(--blue)}
#pair{border-bottom:1px solid var(--rule)}
#pair[open]{padding-bottom:20px}
#pair p{margin:12px 0}
#pair dl{display:grid;grid-template-columns:auto minmax(0,1fr);align-items:center;gap:6px 14px;width:fit-content}
#pair dd{margin:0}
#pair code{font:13px var(--mono);color:var(--ink)}
#pair label{display:block;font-weight:600;margin-bottom:6px;color:var(--ink)}
#pair-code{flex:1;min-width:min(240px,100%);font:16px var(--mono);border:1px solid var(--muted);border-radius:3px;padding:11px;color:var(--ink)}
#pair .actions{justify-content:start;margin-top:16px}
#pair .actions button{padding:7px 12px}
#pair-result:empty{margin:0}
dialog{max-width:min(410px,92%);padding:26px;border:1px solid;background:var(--paper);color:var(--ink)}
dialog::backdrop{background:#12162088}
dialog p{margin:16px 0}
dialog strong{font-family:var(--mono)}
.actions{justify-content:flex-end}
@media(max-width:760px){
  #config,.columns{grid-template-columns:repeat(2,minmax(0,1fr))}
  .columns{grid-template-columns:100%;gap:0}
  #route{grid-template-columns:100%}
  #links{display:none}
  #target{min-height:0}
  .profile{padding-block:13px}
  .intro{padding:24px 0 20px}
  #stamp{text-align:left}
  header,nav{font-size:13px}
  #config div{padding-block:12px}
  .profile .role{font-size:10px}
  .check .cta{width:100%}
}
</style>
</head>
<body>
<header>
  <div class="brand"><svg viewBox="0 0 36 36" aria-hidden="true" width="32" height="32" fill="none" stroke="currentColor" stroke-width="2.5"><path d="M18 33V4m0 18C18 12 7 16 7 7m11 14C18 12 29 16 29 7M18 22c0 7-10 3-13 10m13-10c0 7 10 3 13 10"/><g fill="currentColor"><circle cx="7" cy="7" r="2"/><circle cx="18" cy="4" r="2"/><circle cx="29" cy="7" r="2"/></g></svg>Rhizo</div>
  <nav><a href="/workspace">← Workspace</a><button id="refresh" type="button">Refresh</button></nav>
</header>
<main>
  <div class="intro row">
    <div><p class="kicker">Private workspace</p><h1>Model operations</h1></div>
    <p class="subtle" id="stamp" role="status">Loading configuration…</p>
  </div>
  <p id="problem" role="alert"></p>
  <noscript>Enable JavaScript to inspect the current configuration.</noscript>
  <div id="report" hidden>
    <dl id="config">
      <div><dt>Connection</dt><dd id="mode"></dd></div>
      <div><dt>Primary</dt><dd id="primary"></dd></div>
      <div><dt>Judge</dt><dd id="judge"></dd></div>
      <div><dt>Private evaluation sample</dt><dd id="capture"></dd></div>
    </dl>
    <details id="pair" hidden>
      <summary>Connect Pi or Pi Roam</summary>
      <p>In a private terminal on macOS or Linux, run the command for your client from the <code>glim-think</code> directory.</p>
      <dl>
        <dt>Pi</dt><dd><code>node scripts/pi-session.mjs pi</code></dd>
        <dt>Pi Roam</dt><dd><code>node scripts/pi-session.mjs roam</code></dd>
      </dl>
      <p>Confirm that your terminal uses this Worker origin before approving access. <code id="pair-origin"></code></p>
      <p id="pair-help">Paste only the pairing code you just generated. Never paste an API key or approve a code someone sent you.</p>
      <label for="pair-code">Pairing code</label>
      <div class="row">
        <input id="pair-code" autocomplete="off" autocapitalize="none" spellcheck="false" aria-describedby="pair-help" placeholder="pi-… or roam-…">
        <button type="button" class="cta" id="review-pair">Review access</button>
      </div>
      <div class="actions">
        <button type="button" id="revoke-pi">Revoke Pi</button>
        <button type="button" id="revoke-roam">Revoke Pi Roam</button>
      </div>
      <p id="pair-result" role="status"></p>
    </details>
    <details id="profile-check" hidden><summary>Compare Pi and Roam configuration</summary><p class="subtle">Run npm run pi:check from the evaluation project and compare this fingerprint. Matching profiles still need separate service access.</p><code id="fingerprint"></code></details>
    <section aria-labelledby="inspect">
      <div class="row"><h2 id="inspect">Route inspector</h2><p class="subtle">Preview a profile for free. Selection stays on this page.</p></div>
      <div id="route">
        <div id="profiles" role="radiogroup" aria-label="Preview a profile"></div>
        <div id="links" aria-hidden="true"></div>
        <div id="target" aria-live="polite" aria-atomic="true">
          <p class="kicker" id="via"></p>
          <p id="destination"></p>
          <p id="routeState"></p>
          <p id="observed"></p>
        </div>
      </div>
    </section>
    <div class="columns">
      <section aria-labelledby="checks">
        <div class="row"><h2 id="checks">Connection checks</h2></div>
        <p class="subtle" id="checkInfo"></p>
        <div class="check"><p id="latest"></p><button class="cta" type="button" id="probe" disabled>Check primary</button></div>
        <p id="outcome" role="status"></p>
        <div id="history"></div>
        <h3>Daily illustration</h3>
        <p class="subtle" id="imageConfig"></p>
        <p id="dailyStatus"></p>
      </section>
      <section aria-labelledby="quality">
        <div class="row"><h2 id="quality">Model quality</h2></div>
        <p id="source" class="subtle"></p>
        <div id="scores"></div>
        <h3>Evaluation outcomes · 7 days</h3>
        <div id="summary"></div>
      </section>
    </div>
  </div>
</main>
<dialog id="confirm" aria-labelledby="question" aria-describedby="charge">
  <h2 id="question">Check primary?</h2>
  <p id="charge">This sends one billable request to <strong id="recipient"></strong> using the server’s current primary route. Your preview selection has no effect.</p>
  <div class="actions"><button type="button" id="cancel" autofocus>Cancel</button><button type="button" class="cta" id="send">Send one request</button></div>
</dialog>
<dialog id="pair-confirm" aria-labelledby="pair-title" aria-describedby="pair-terms">
  <h2 id="pair-title"></h2>
  <p id="pair-terms"></p>
  <div class="actions">
    <button type="button" id="pair-cancel" autofocus>Cancel</button>
    <button type="button" class="cta" id="pair-send"></button>
  </div>
</dialog>
<script>
"use strict";
const byId = id => document.getElementById(id);
const endpoint = "/workspace/model-ops";
const modal = byId("confirm");
let snapshot, selected, busy = false, fresh = false;

function element(tag, value, className) {
  const item = document.createElement(tag);
  if (value != null) item.textContent = value;
  if (className) item.className = className;
  return item;
}
function empty(message) {
  return element("p", message, "empty");
}
function stamp(value) {
  const date = new Date(value);
  if (!Number.isFinite(date.getTime())) return "Unknown time";
  return date.toISOString().slice(0, 19).replace("T", " ") + " UTC";
}
function elapsed(ms) {
  return Number.isFinite(ms) && ms >= 0 ? Math.round(ms).toLocaleString() + " ms" : "—";
}
function result(check) {
  if (check.ok) return "Passed";
  return check.reason ? "Failed · " + check.reason.replaceAll("_", " ") : "Failed";
}
function percent(score) {
  return Number.isFinite(score) ? (score * 100).toFixed(1) + "%" : "—";
}
function setBusy(value) {
  busy = value;
  byId("refresh").disabled = value;
  byId("probe").disabled = value || !fresh || !snapshot?.configured || !snapshot.primary;
  byId("send").disabled = byId("probe").disabled;
  for (const id of ["pair-code", "review-pair", "revoke-pi", "revoke-roam", "pair-send"]) {
    byId(id).disabled = value || !fresh || snapshot?.managed !== true;
  }
}

const pairing = byId("pair-confirm");
const pairCode = byId("pair-code");
const pairResult = byId("pair-result");
let pendingSession = null;
function clearPairing() {
  pendingSession = null;
  pairCode.value = "";
  pairing.close();
}
function reviewSession(client) {
  if (busy || !fresh || snapshot?.managed !== true || pairing.open) return;
  const approve = !client;
  const code = pairCode.value.trim();
  pairCode.value = "";
  pairResult.textContent = "";
  if (approve) {
    client = /^(pi|roam)-[a-f0-9]{64}$/.exec(code)?.[1];
    if (!client) {
      pairResult.className = "bad";
      pairResult.textContent = "Use the complete pairing code from your local command.";
      pairCode.focus();
      return;
    }
  }
  const name = client === "pi" ? "Pi" : "Pi Roam";
  pendingSession = { client, name, body:approve ? {action:"approve", code} : {action:"revoke", client} };
  byId("pair-title").textContent = (approve ? "Connect " : "Revoke ") + name + "?";
  byId("pair-terms").textContent = approve
    ? "Approve only a code you generated yourself. This replaces your current " + name + " session and allows up to 24 billable calls in one hour, with up to 4,096 output tokens each."
    : "This blocks new requests from the current " + name + " session. Requests in progress may finish.";
  byId("pair-send").textContent = approve ? "Approve access" : "Revoke access";
  pairing.showModal();
}
byId("review-pair").addEventListener("click", () => reviewSession());
pairCode.addEventListener("keydown", event => {
  if (event.key === "Enter" && !event.isComposing) {
    event.preventDefault();
    reviewSession();
  }
});
byId("pair").addEventListener("toggle", () => {
  if (!byId("pair").open) pairCode.value = "";
});
for (const client of ["pi", "roam"]) byId("revoke-" + client).addEventListener("click", () => reviewSession(client));
byId("pair-cancel").addEventListener("click", clearPairing);
pairing.addEventListener("cancel", clearPairing);
window.addEventListener("pagehide", clearPairing);
byId("pair-send").addEventListener("click", async () => {
  if (!pendingSession || !pairing.open || byId("pair-send").disabled) return;
  const { client, name, body } = pendingSession;
  clearPairing();
  setBusy(true);
  pairResult.className = "";
  pairResult.textContent = "Updating access…";
  try {
    const response = await fetch(endpoint + "/session", {
      method:"POST", mode:"same-origin", cache:"no-store", redirect:"error",
      headers:{"Content-Type":"application/json"}, body:JSON.stringify(body), signal:AbortSignal.timeout(15000)
    });
    if (!response.ok) throw new Error();
    const change = await response.json();
    const approve = body.action === "approve";
    if (change?.ok !== true || change.client !== client || (approve
        ? typeof change.expiresAt !== "string" || !Number.isFinite(Date.parse(change.expiresAt))
        : change.expiresAt !== null)) throw new Error();
    pairResult.className = "good";
    pairResult.textContent = approve ? name + " approved until " + stamp(change.expiresAt) + ". Return to your terminal."
      : name + " access revoked.";
  } catch {
    pairResult.className = "bad";
    pairResult.textContent = "Access change unconfirmed. Check your sign-in and revoke access if in doubt.";
  } finally {
    setBusy(false);
  }
});

// The wires describe the selected preview, never observed traffic.
function drawLinks() {
  const profiles = snapshot.profiles;
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("viewBox", "0 0 100 100");
  svg.setAttribute("preserveAspectRatio", "none");
  const active = profiles.findIndex(p => p.id === selected);
  const order = profiles.map((_, i) => i).filter(i => i !== active);
  if (active >= 0) order.push(active);
  for (const i of order) {
    const y = 100 * (i + 0.5) / profiles.length;
    const wire = document.createElementNS(svg.namespaceURI, "path");
    wire.setAttribute("d", "M0 " + y + " C50 " + y + " 48 50 100 50");
    wire.setAttribute("fill", "none");
    wire.setAttribute("vector-effect", "non-scaling-stroke");
    wire.setAttribute("stroke", i === active ? "var(--blue)" : "#bfc3c5");
    wire.setAttribute("stroke-width", i === active ? "2.5" : "1");
    svg.append(wire);
  }
  byId("links").replaceChildren(svg);
}
function preview(profile) {
  selected = profile?.id;
  drawLinks();
  byId("via").textContent = profile ? profile.role + " / " + profile.provider : "Route preview";
  byId("destination").textContent = profile?.modelId || "No model assigned";
  const available = profile?.configured && profile.modelId;
  byId("routeState").textContent = !available ? "Unavailable in this configuration"
    : profile.role === "decision" ? "Configured for routing decisions only" : "Configured for text generation";
  const check = profile?.modelId && snapshot.history.find(entry => entry.model === profile.modelId);
  byId("observed").textContent = check
    ? "Last model check · " + result(check) + " · " + elapsed(check.latencyMs) + " · " + stamp(check.at)
    : "No recorded check for this model.";
}
function renderProfiles() {
  const {profiles, primary} = snapshot;
  const target = profiles.find(p => p.id === selected) || (snapshot.mode === "pi" && profiles.find(p => p.id === "pi"))
    || profiles.find(p => p.modelId === primary)
    || profiles.find(p => p.configured) || profiles[0];
  const list = byId("profiles");
  list.replaceChildren();
  if (!target) list.append(empty("No model profiles available."));
  for (const profile of profiles) {
    const label = element("label", null, "profile");
    const radio = element("input");
    radio.type = "radio";
    radio.name = "preview";
    radio.checked = profile === target;
    radio.addEventListener("change", () => preview(profile));
    label.append(radio, element("span", profile.label || profile.id),
      element("span", profile.configured ? profile.role : "Off", "role"));
    list.append(label);
  }
  preview(target);
}
function table(headings, rows) {
  const grid = element("table");
  const labels = grid.createTHead().insertRow();
  for (const heading of headings) {
    const th = element("th", heading);
    th.scope = "col";
    labels.append(th);
  }
  const body = grid.createTBody();
  for (const values of rows) {
    const row = body.insertRow();
    for (const value of values) row.insertCell().append(value);
  }
  return grid;
}
function renderChecks() {
  const {primary, configured, history} = snapshot;
  const latest = history.find(check => check.model === primary);
  byId("checkInfo").textContent = !configured || !primary ? "Configure a primary model to enable a live check."
    : "One billable request to " + primary + ". Previewing a profile does not change the primary.";
  byId("latest").textContent = !latest ? "No recorded primary check."
    : "Last primary check · " + result(latest) + " · " + elapsed(latest.latencyMs);
  byId("history").replaceChildren(history.length ? table(["Model / UTC", "Result", "Latency"], history.map(check => {
    const name = element("div", check.model);
    name.append(element("small", stamp(check.at).replace(" UTC", "")));
    return [name, element("span", result(check), check.ok ? "good" : "bad"), elapsed(check.latencyMs)];
  })) : empty("No connection checks recorded."));
  const image = snapshot.image;
  byId("imageConfig").textContent = !image ? "Image configuration unavailable."
    : (image.dailyRenderer === "lattice" ? "Daily lattice rendered on the Worker. Custom images use "
      : image.dailyRenderer === "invalid" ? "Invalid daily renderer. Custom images use " : "Daily and custom images use ") +
      (image.model || "Invalid GPT Image model") + " · " +
      (image.keyConfigured ? "Direct OpenAI key present. Image access unverified." : "Direct OpenAI key missing.");
  const job = image?.latest;
  byId("dailyStatus").textContent = !image || job?.status === "unavailable" ? "Daily history unavailable."
    : !job ? "No daily job recorded."
    : ["Last job for " + job.date, job.status, job.reason].filter(Boolean).join(" · ").replaceAll("_", " ");
  byId("dailyStatus").className = job?.status === "failed" || job?.status === "missing_artifact" ? "bad" : "";
}
function renderQuality() {
  const {quality, provenance, summary} = snapshot;
  const scores = byId("scores");
  scores.replaceChildren();
  byId("source").textContent = provenance === "experiment" ? "Controlled experiment · mean score"
    : provenance === "per_run" ? "Production samples · average pass rate" : "No current scorecard";
  const measured = quality.filter(row => Number.isFinite(row.score) && row.score >= 0 && row.score <= 1 && row.n > 0);
  if (provenance === "none" || !measured.length) scores.append(empty("No model scores available."));
  else for (const {model, score, n} of measured) {
    const group = element("div", null, "score");
    const heading = element("div", null, "row");
    heading.append(element("b", model), element("span", percent(score) + " · n = " + n));
    const meter = element("div", null, "meter");
    meter.setAttribute("aria-hidden", "true");
    const bar = element("span");
    bar.style.width = (score * 100) + "%";
    meter.append(bar);
    group.append(heading, meter);
    scores.append(group);
  }
  byId("summary").replaceChildren(summary.length ? table(["Label", "Count", "Mean score"],
    summary.map(row => [row.label || "Unlabeled", String(row.count), percent(row.avg_score)]))
    : empty("No evaluation outcomes in this window."));
}

function validCheck(check) {
  return typeof check?.ok === "boolean" && typeof check.model === "string"
    && typeof check.reason === "string" && Number.isFinite(check.latencyMs);
}
async function refresh() {
  setBusy(true);
  clearPairing();
  byId("pair").hidden = true;
  pairResult.textContent = "";
  byId("problem").textContent = "";
  byId("stamp").textContent = "Reading configuration…";
  try {
    const response = await fetch(endpoint, {cache:"no-store", mode:"same-origin", redirect:"error", signal:AbortSignal.timeout(15000)});
    if (response.status === 401 || response.status === 403) byId("report").hidden = true;
    if (!response.ok) throw new Error();
    const data = await response.json();
    if (!["direct", "pi"].includes(data.mode) || typeof data.configured !== "boolean"
        || ![data.profiles, data.quality, data.summary, data.history].every(Array.isArray)
        || !data.history.every(validCheck)) throw new Error();
    data.history.sort((a, b) => Date.parse(b.at) - Date.parse(a.at));
    snapshot = data;
    byId("mode").textContent = data.mode === "pi" ? "Pi" : "Direct";
    byId("primary").textContent = data.primary || "Unassigned";
    byId("judge").textContent = data.judge || "Unassigned";
    byId("capture").textContent = data.capture ? "On · 3h retention" : "Off";
    byId("pair").hidden = data.managed !== true;
    byId("pair-origin").textContent = location.origin;
    byId("profile-check").hidden = !data.fingerprint;
    byId("fingerprint").textContent = data.fingerprint || "";
    renderProfiles();
    renderChecks();
    renderQuality();
    byId("stamp").textContent = "Updated " + stamp(data.utc);
    byId("report").hidden = false;
    fresh = true;
  } catch {
    fresh = false;
    byId("stamp").textContent = byId("report").hidden ? "Unavailable" : "Previous snapshot";
    byId("problem").textContent = "Could not refresh the private workspace. Check your session and refresh to try again.";
  } finally {
    setBusy(false);
  }
}

byId("refresh").addEventListener("click", () => {
  if (!busy) {
    byId("outcome").textContent = "";
    refresh();
  }
});
byId("probe").addEventListener("click", () => {
  if (byId("probe").disabled) return;
  byId("recipient").textContent = snapshot.primary;
  modal.showModal();
});
byId("cancel").addEventListener("click", () => modal.close());
byId("send").addEventListener("click", async () => {
  if (!modal.open || busy || byId("send").disabled) return;
  modal.close();
  setBusy(true);
  const outcome = byId("outcome");
  outcome.className = "";
  outcome.textContent = "Checking " + snapshot.primary + "…";
  try {
    const response = await fetch(endpoint + "/probe", {
      method:"POST", mode:"same-origin", cache:"no-store", redirect:"error",
      headers:{"Content-Type":"application/json"}, body:"{}", signal:AbortSignal.timeout(90000)
    });
    const check = await response.json();
    if (!validCheck(check) || (!response.ok && check.ok)) throw new Error();
    outcome.className = check.ok ? "good" : "bad";
    outcome.textContent = check.model + " · " + result(check) + " · " + elapsed(check.latencyMs)
      + (check.saved === false ? " · Receipt unavailable. The check ran." : "");
  } catch {
    outcome.className = "bad";
    outcome.textContent = "Check unconfirmed. Review recent checks before sending another request.";
  } finally {
    await refresh();
  }
});
refresh();
</script>
</body>
</html>`;
}
