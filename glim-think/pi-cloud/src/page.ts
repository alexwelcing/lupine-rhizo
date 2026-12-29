import { controls, panel } from "../google/panel";
import { comparisons } from "./benchmark";
import { alloy } from "./alloy";
import { privateHeaders } from "./common";

export function consolePage(google = false) {
  const nonce = crypto.randomUUID();
  return new Response(`<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Pi · Rhizo</title>
<style nonce="${nonce}">
:root{--ink:#1a1e22;--muted:#565e62;--line:#cccec6;--blue:#183dc5;--paper:#f8f7f0}
*{box-sizing:border-box}
[hidden]{display:none!important}
fieldset{min-width:0;border:0;margin:16px 0;padding:0}
legend{font:22px Georgia,serif;padding:0}
fieldset textarea,select{margin:5px 0 12px}
select{padding:7px;font:inherit;max-width:100%}
#journal{overflow-wrap:anywhere}
#journal article{margin-bottom:10px}
#response{white-space:pre-wrap}
body{background:var(--paper);color:var(--ink);font:15px/1.5 system-ui;margin:0}
main{width:min(1100px,91%);margin:auto;padding:24px 0}
header,nav,.bar,form{display:flex;gap:10px;align-items:center;flex-wrap:wrap}
header,.bar{justify-content:space-between}
header{font:bold 24px Georgia,serif;letter-spacing:-.04em;border-bottom:1px solid;padding-bottom:20px}
small,dt,.tag{font:600 11px/1.4 ui-monospace,monospace;text-transform:uppercase;letter-spacing:.08em;color:var(--muted)}
h1,h2{font:normal 38px/1.1 Georgia,serif;letter-spacing:-.04em;margin:0}
h2{font-size:28px}
.layout{display:grid;grid-template-columns:minmax(0,2fr) minmax(240px,1fr);gap:6%}
section,aside{border-top:2px solid;padding-top:15px}
button,textarea{border-radius:3px;border:1px solid;padding:10px 15px;color:inherit;background:transparent;font:inherit}
button{font-size:14px;font-weight:600;cursor:pointer}
button.primary{background:var(--blue);color:white;border-color:var(--blue)}
button:hover:enabled{background:var(--ink);color:white}
button:disabled{opacity:.48;cursor:default}
button:focus-visible,textarea:focus-visible{outline:3px solid #aa5a00;outline-offset:3px}
details,#review{margin:16px 0;padding:14px;background:#ecefe7;overflow-wrap:anywhere}
summary{cursor:pointer;font-weight:600}
#snapshot,#decision{white-space:pre-wrap;font-size:14px}
#sensitivity table{width:100%;border-collapse:collapse;font-size:14px;font-variant-numeric:tabular-nums}
#sensitivity th,#sensitivity td{padding:4px 0;border-bottom:1px solid var(--line);text-align:right}
#sensitivity th:first-child{text-align:left}
#sensitivity caption{text-align:left;margin-bottom:4px;font-weight:600}
#review textarea{margin:8px 0}
#notes{margin-top:12px}
#items button{display:block;width:100%;margin:8px 0;text-align:left;white-space:pre-wrap;overflow-wrap:anywhere;background:white}
#items button:hover{background:var(--ink)}
#notice{min-height:24px;color:#8e3000}
#log{max-height:50vh;overflow:auto;padding:16px 0}
article{padding:12px 0;border-bottom:1px solid var(--line);white-space:pre-wrap;overflow-wrap:anywhere}
article small{display:block;margin-bottom:7px;color:var(--blue)}
form{justify-content:space-between}
textarea{display:block;width:100%;resize:vertical;border-color:#767874;background:white}
aside p,dd,.quiet{font-size:14px;color:var(--muted)}
dd{margin:5px 0 16px}
#state{color:var(--blue);font-weight:600}
@media(max-width:760px){.layout{display:flex;flex-direction:column;gap:36px}main{padding-top:18px}h1{font-size:32px}}
</style>
</head>
<body><main>
<header>Rhizo<small>Private workspace &nbsp; / &nbsp; Cloudflare</small></header>
<p role="status" id="notice">Opening your workspace…</p>
<div class="layout">
<section aria-label="Pi">
<div class="bar"><h1>Pi</h1><nav><button id="prev" disabled aria-label="Previous chat">←</button><small id="thread">Chat</small><button id="next" disabled aria-label="Next chat">→</button><button id="new" disabled>New chat</button></nav></div>
<nav id="notes"><button id="browse" aria-expanded="false" aria-controls="notebook" disabled>Saved research notes</button><button id="latest" hidden>Return to current chat</button></nav>
<div id="notebook" hidden>
<p class="quiet" id="range" role="status"></p>
<div id="items"></div>
<nav><button id="newer">Newer chats</button><button id="older">Older chats</button></nav>
</div>
<details id="case" hidden>
<summary id="comparison">Review evidence · Ni, Cu or FCC alloys</summary>
<div id="chooser">
<label for="material">Study </label><select id="material"></select>
<span class="quiet">Choose before drafting. Clear all fields, including observations, to switch studies.</span>
</div>
<p id="snapshot"></p>
<div id="sensitivity" hidden>
<table><caption>Mean absolute error (GPa) when one constant is omitted from both sets</caption>
<thead id="potentials"></thead><tbody id="scores"></tbody></table>
<p id="effect"></p>
<p class="quiet">Historical CSV snapshot. These rows show how the choice of constants affects the ranking. They cannot establish accuracy on a new specimen.</p>
</div>
<a id="export">Download public comparison (JSON)</a>
<p id="catalog" hidden><a href="https://library.lupine.science/evidence/#fcc-alloy-01" target="_blank" rel="noopener noreferrer" referrerpolicy="no-referrer">Check the Library for corrections to this replay</a></p>
<fieldset id="proposal">
<legend>Record a private hypothesis</legend>
<p class="quiet">Save against the evidence above before asking Pi. Saved entries cannot be edited. You can add follow-ups later.</p>
<button id="audit" hidden>Use the replay question and falsifier</button>
<label for="hypothesis">What do you predict?</label>
<textarea id="hypothesis" rows="2" maxlength="1000"></textarea>
<label for="criterion">What specific result would falsify it?</label>
<textarea id="criterion" rows="2" maxlength="1000"></textarea>
<label><input type="checkbox" id="observed"> I already have an observed result</label>
<div id="observation" hidden>
<label for="result">Observed result, separate from the prediction</label>
<textarea id="result" rows="2" maxlength="1000"></textarea>
<label for="source">Source or run reference</label>
<textarea id="source" rows="1" maxlength="300"></textarea>
</div>
<p><button class="primary" id="propose">Save without Pi</button></p>
</fieldset>
<nav><button id="compare">Send comparison to Pi</button><button id="copy">Copy public brief for Roam</button></nav>
<p class="quiet" id="copied" role="status">Paste the brief into Roam for a separate review. Only sending starts inference.</p>
</details>
<div id="journal" hidden>
<h2 tabindex="-1" id="title">Private decision</h2>
<div id="timeline"></div>
<p class="quiet">Observations are human reports. Rhizo does not verify them or change research status.</p>
<div id="advice">
<strong>Optional Pi critique</strong>
<p class="quiet" id="disclosure">One metered attempt sends the public brief, hypothesis and falsification criterion to Workers AI. Observed result fields and follow-ups stay private.</p>
<button id="critique">Request Pi critique</button>
<p id="response" role="status"></p>
</div>
<fieldset id="update">
<legend>Append a human follow-up</legend>
<label for="kind">Type </label><select id="kind"><option value="proposed">Proposed next check</option><option value="observed">Observed result</option></select>
<label for="detail">What would you test or what did you find?</label>
<textarea id="detail" rows="2" maxlength="1000"></textarea>
<div id="citation" hidden><label for="reference">Source or run reference</label>
<textarea id="reference" rows="1" maxlength="300"></textarea></div>
<button id="append">Save follow-up</button>
</fieldset>
<p id="capacity" class="quiet"></p>
</div>
<div id="log" role="log"></div>
<div id="review" hidden>
<strong id="reviewTitle">Private research note</strong>
<p class="quiet">Pi’s first reply is advice only. Saving once attaches your note to that reply without sending it to either model or changing research status.</p>
<div id="draft"><label for="note">What would you check next, and what result would change your interpretation?</label>
<textarea id="note" rows="3" maxlength="1000"></textarea>
<button id="record">Save final note</button></div>
<div id="decision" tabindex="-1"></div>
</div>
<div id="conversation"><form><textarea id="message" required maxlength="4096" rows="4" aria-label="Message" placeholder="Ask Pi a question…" disabled></textarea>
<span class="quiet" id="count"></span><button class="primary" id="send" disabled>Send to Pi</button></form>
<p class="quiet">Pi saves each turn privately. Sending a message uses Workers AI. Each app allows up to 24 model attempts per hour.</p></div>
</section>
<aside>
<div class="bar"><h2>Pi Roam</h2><button id="refresh">Refresh</button></div>
<p id="state"></p>
<dl><dt>Last saved</dt><dd id="saved">Checking…</dd></dl>
<nav><button id="open" class="primary" disabled>Open Roam</button><button id="save" disabled>Save and stop</button></nav>
<p>Roam runs in a private container for up to 30 minutes. Opening it starts metered compute. Pi and Roam keep separate conversations.</p>
<p>Return here to save and stop Roam. A clean stop saves its conversation databases. An unexpected stop loses changes since the last save. Files and uploads are temporary.</p>
<p>Keep credentials and sensitive files out of this pilot.</p>
${google ? panel : ""}
</aside></div>
</main>
<script nonce="${nonce}">
const el = id => document.getElementById(id);
const comparisons = ${JSON.stringify([...comparisons, alloy]).replaceAll("<", "\\u003c")};
let state, notes, working = false;
for(const {material,name} of comparisons) el("material").add(new Option(name+" ("+material+")",material));
const selection=()=>comparisons.find(item=>item.material===el("material").value);
el("material").onchange=()=>render();
function proposalStarted() {
  // Even a temporarily hidden observation belongs to the original material.
  return el("observed").checked||
    ["hypothesis","criterion","result","source"].some(id=>el(id).value.length>0);
}
function lockSelection() {
  el("material").disabled=working||proposalStarted();
  el("audit").hidden=!selection()?.record.plan;
  el("audit").disabled=el("material").disabled;
}
el("audit").onclick=()=>{
  const plan=selection()?.record.plan;
  if(working||!plan||proposalStarted()) return;
  el("hypothesis").value=plan.hypothesis;
  el("criterion").value=plan.falsifier;
  lockSelection();
  el("hypothesis").focus();
};
el("proposal").oninput=lockSelection;
const drafts = new Map();
el("note").oninput=()=>drafts.set(state.chat.thread,el("note").value);
el("copy").onclick=async()=>{
  const snapshot=el("snapshot").textContent;
  el("copy").disabled=true;
  let message;
  try {
    await navigator.clipboard.writeText(snapshot);
    message="Public brief copied. Open Roam and paste it into a new conversation.";
  } catch {
    message="Clipboard unavailable. Select and copy the public brief above.";
  }
  el("copy").disabled=false;
  if(el("snapshot").textContent===snapshot) el("copied").textContent=message;
};
async function rpc(name, body={}) {
  const response = await fetch("/rhizo/"+name,{method:"POST",redirect:"error",headers:{"Content-Type":"application/json"},body:JSON.stringify(body)});
  if(!response.ok) throw new Error(response.status===429?"Limit reached. Wait before sending again.":response.status===409?"The session changed. Refresh to check its state.":"Request failed. Refresh to check what was saved.");
  return response.json();
}
const studyLabel=material=>material==="FCC-ALLOY-01"?"FCC-ALLOY-01 lattice replay":(material??"Ni")+" elasticity";
function showBrief(text) {
  const target=el("snapshot");
  target.replaceChildren();
  for(const [index,part] of text.split(/(https:\\/\\/github\\.com\\/alexwelcing\\/lupine-rhizo\\/blob\\/[0-9a-f]{40}\\/(?:nist_benchmark\\.csv#L[0-9]+-L[0-9]+|replication\\/alloy-lattice\\/(?:steps\\.csv|points\\.csv|PROTOCOL\\.md|replay\\.py)))/).entries()) {
    if(index%2===0) { target.append(part); continue; }
    const link=document.createElement("a");
    link.href=link.textContent=part;
    link.target="_blank";
    link.rel="noopener noreferrer";
    target.append(link);
  }
  // Never infer a comparison from a legacy label or attach private fields.
  const record=comparisons.find(c=>c.evidence===text)?.record;
  el("sensitivity").hidden=!record?.scores;
  el("catalog").hidden=!record?.replay;
  const link=el("export");
  link.hidden=!record;
  link.removeAttribute("href");
  link.removeAttribute("download");
  if(!record) return;
  link.href="data:application/json;charset=utf-8,"+encodeURIComponent(JSON.stringify(record));
  link.textContent=record.replay?"Download public work packet (JSON)":"Download public comparison (JSON)";
  if(record.replay) {
    link.download=record.study+".json";
    return;
  }
  const row=(label,values,tag)=>{
    const tr=document.createElement("tr"), heading=document.createElement("th");
    heading.textContent=label;
    tr.append(heading);
    for(const value of values) {
      const cell=document.createElement(tag);
      cell.textContent=value; tr.append(cell);
    }
    return tr;
  };
  const names=record.series.map(s=>s.potential);
  el("potentials").replaceChildren(row("Omitted",names,"th"));
  el("scores").replaceChildren(...record.scores.map(s=>row(s.omit??"None",names.map(n=>s.maeGPa[n].toFixed(3)),"td")));
  const [full,...checks]=record.scores;
  const flips=checks.filter(s=>s.lowerMAE!==full.lowerMAE);
  el("effect").textContent=full.lowerMAE+" has the lower three-constant mean absolute error. "+
    (flips.length?flips.map(s=>"Omitting "+s.omit+" shifts the lower mean error to "+s.lowerMAE+".").join(" "):
      "The ranking holds when any one constant is omitted.");
  link.download="rhizo-"+record.material+"-elastic-v1.json";
}
let editor, proposalId, updateId, pending;
const decisionDrafts=new Map();
const fields=["hypothesis","criterion","result","source","detail","reference","kind"];
el("observed").onchange=()=>{el("observation").hidden=!el("observed").checked;};
el("kind").onchange=()=>{el("citation").hidden=el("kind").value!=="observed";};
function renderDecision(chat) {
  const {decision:d,critique:c}=chat;
  const key=chat.thread+":"+(d?.id||"");
  if(editor!==key) {
    // Keep drafts only for this page lifetime, including retry identifiers.
    if(editor && (proposalStarted()||el("material").selectedIndex>0||
        el("detail").value||el("reference").value||el("kind").value==="observed")) {
      const values=Object.fromEntries(fields.map(id=>[id,el(id).value]));
      decisionDrafts.set(editor,{values,material:el("material").value,observed:el("observed").checked,proposalId,updateId});
    }
    editor=key;
    const draft=decisionDrafts.get(key);
    decisionDrafts.delete(key);
    if(d) decisionDrafts.delete(chat.thread+":");
    for(const id of fields) el(id).value=draft?.values[id]??(id==="kind"?"proposed":"");
    el("material").value=draft?.material??comparisons[0].material;
    el("observed").checked=draft?.observed??false;
    el("kind").onchange();
    el("observed").onchange();
    proposalId=draft?.proposalId??crypto.randomUUID();
    updateId=draft?.updateId??crypto.randomUUID();
  }
  el("proposal").hidden=!!d||!!chat.entries.length;
  el("proposal").disabled=working||chat.thread!==chat.current;
  el("journal").hidden=!d;
  el("conversation").hidden=el("log").hidden=!!d;
  const timeline=el("timeline");
  timeline.replaceChildren();
  el("response").textContent="";
  if(!d) return;
  // The write may have succeeded even if the append response was lost.
  const committed=d.updates.find(item=>item.id===updateId);
  if(committed) {
    updateId=crypto.randomUUID();
    if(committed.kind===el("kind").value && committed.text===value("detail") &&
        (committed.kind==="proposed"||committed.source===value("reference"))) {
      el("detail").value=el("reference").value="";
      el("kind").value="proposed";
      el("kind").onchange();
    }
  }
  function entry(title,item,text) {
    const row=document.createElement("article"),label=document.createElement("small");
    label.textContent="You · "+title+" · "+new Date(item.savedAt).toLocaleString();
    row.append(label,document.createTextNode(text));
    timeline.append(row);
  }
  entry("Proposed hypothesis",d,d.hypothesis+"\\n\\nFalsifying result · "+d.criterion);
  if(d.observation) entry("Observed result",d,d.observation.result+"\\nSource · "+d.observation.source);
  for(const item of d.updates) {
    if(item.kind==="observed") entry("Observed result",item,item.text+"\\nSource · "+item.source);
    else entry("Proposed next check",item,item.text);
  }
  el("update").disabled=working;
  el("update").hidden=d.updates.length>=12;
  el("capacity").textContent=d.updates.length+" of 12 follow-ups saved. Entries cannot be edited.";
  el("critique").disabled=working||!!pending||chat.busy;
  el("critique").hidden=el("disclosure").hidden=!!c;
  el("response").textContent=c?.answer?"Pi · advice only · "+new Date(c.startedAt).toLocaleString()+"\\n"+c.answer:
    pending?.thread===chat.thread&&pending.id===d.id?"Pi is reviewing the proposal…":c?"No confirmed critique. Your decision is saved. Refresh to check for an answer.":"";
}
function render() {
  if(!state) return;
  const {chat,roam} = state;
  renderDecision(chat);
  const active=chat.thread===chat.current;
  const blocked=chat.entries.some(row=>!row.answer);
  el("thread").textContent="Chat "+chat.thread+" of "+chat.current;
  el("prev").disabled=working||chat.thread<=1;
  el("next").disabled=working||active;
  el("new").disabled=working||chat.busy||!active||(!chat.entries.length&&!chat.decision);
  el("send").disabled=el("message").disabled=working||!!chat.decision||!active||chat.busy||blocked||chat.entries.length>=24;
  el("count").textContent=!active?"Previous chat":chat.busy?"Pi is answering…":blocked?"Interrupted. Start a new chat.":chat.entries.length>=24?"Start a new chat.":chat.entries.length+" of 24 turns";
  el("latest").hidden=active;
  el("browse").disabled=el("latest").disabled=working;
  el("browse").setAttribute("aria-expanded",String(!!notes));
  el("notebook").hidden=!notes;
  el("items").replaceChildren();
  if(notes) {
    const {start,end,items}=notes;
    el("range").textContent="Chats "+start+"–"+end+" · "+(items.length?"Newest chat first":"No saved notes in this range");
    el("newer").disabled=working||end>=chat.current;
    el("older").disabled=working||start<=1;
    for(const item of items) {
      const button=document.createElement("button");
      button.textContent="Chat "+item.thread+" · "+studyLabel(item.material)+" · "+new Date(item.savedAt).toLocaleString()+"\\n"+item.preview;
      button.disabled=working;
      button.onclick=async()=>{
        await load(item.thread);
        if(!notes) el(state.chat.decision?"title":"decision").focus();
      };
      el("items").append(button);
    }
  }
  const first=chat.entries[0];
  const reviewed=first?.benchmark;
  el("case").hidden=!!first&&!reviewed;
  el("compare").hidden=!!first||!!chat.decision;
  el("compare").disabled=el("send").disabled;
  const saved=chat.decision||(reviewed?first:null);
  // Before the material selector all saved comparisons were nickel.
  const label=studyLabel(saved?.material);
  el("chooser").hidden=!!saved;
  lockSelection();
  el("comparison").textContent=saved?label+" · saved evidence":"Review evidence · Ni, Cu or FCC alloys";
  el("title").textContent=label+" · private decision";
  el("reviewTitle").textContent="Private research note · "+label;
  const snapshot=chat.decision?.evidence??(reviewed?first.text:selection().evidence);
  if(el("snapshot").textContent!==snapshot) {
    el("copied").textContent="Paste the brief into Roam for a separate review. Only sending starts inference.";
    showBrief(snapshot);
  }
  el("review").hidden=!reviewed||!first.answer;
  el("draft").hidden=!!first?.review;
  el("note").disabled=el("record").disabled=working||chat.busy;
  el("note").value=drafts.get(chat.thread)||"";
  el("decision").textContent=first?.review?"Saved "+new Date(first.review.savedAt).toLocaleString()+" · "+first.review.note:"";
  const log=el("log");
  log.replaceChildren();
  if(!chat.entries.length) log.textContent="Your first message starts a private conversation.";
  for(const row of chat.entries) for(const [who,text] of [["You",row.text],["Pi",row.answer||(chat.busy?"Waiting…":"No confirmed answer.")]]) {
    const line=document.createElement("article"), label=document.createElement("small");
    label.textContent=row.benchmark?(who==="Pi"?"Pi · recommendation only":"Public benchmark"):who; line.append(label,document.createTextNode(text)); log.append(line);
  }
  log.scrollTop=log.scrollHeight;
  el("state").textContent=roam.busy?"Updating…":roam.interrupted?"Stopped before saving":roam.needsSave?"Save pending":roam.activeUntil?"Running until "+new Date(roam.activeUntil).toLocaleTimeString():"Stopped";
  el("saved").textContent=roam.lastSave?new Date(roam.lastSave).toLocaleString():"No save yet";
  el("open").textContent=roam.interrupted?(roam.lastSave?"Restore last save":"Start fresh"):"Open Roam";
  el("open").disabled=working||roam.busy||roam.needsSave;
  el("save").disabled=working||roam.busy||!(roam.activeUntil||roam.needsSave);
}
async function act(message, task) {
  if(working) return;
  working=true; el("notice").textContent=message; render();
  try { await task(); el("notice").textContent=""; }
  catch(error){ el("notice").textContent=error.message; }
  finally { working=false; render(); }
}
const load = thread => act("Loading…",async()=>{
  state=await rpc("status",{thread});
  notes=undefined;
});
const browse = end => act("Loading private notes…",async()=>{notes=await rpc("notes",{end});});
el("browse").onclick=()=>{
  if(!notes) return browse();
  notes=undefined;
  render();
};
el("older").onclick=()=>browse(notes.start-1);
el("newer").onclick=()=>browse(Math.min(state.chat.current,notes.end+12));
el("latest").onclick=()=>load();
el("refresh").onclick=()=>load(state?.chat.thread);
const value=id=>el(id).value.trim();
function hasDraft() {
  if(el("proposal").hidden||!proposalStarted()) return false;
  el("notice").textContent="Save your hypothesis first or clear the proposal fields to start a separate chat.";
  el("case").open=true;
  return true;
}
el("propose").onclick=()=>{
  const hypothesis=value("hypothesis"), criterion=value("criterion");
  const observation=el("observed").checked?{result:value("result"),source:value("source")}:undefined;
  if(!hypothesis||!criterion||observation&&(!observation.result||!observation.source)) {
    el("notice").textContent="Enter a hypothesis and falsifying result. Observations need a result and source.";
    return;
  }
  act("Saving decision…",async()=>{
    state.chat=await rpc("propose",{thread:state.chat.thread,id:proposalId,evidence:selection().evidence,hypothesis,criterion,observation});
    notes=undefined;
    el("case").open=false;
  });
};
el("append").onclick=()=>{
  const kind=el("kind").value,text=value("detail"),source=kind==="observed"?value("reference"):undefined;
  if(!text||kind==="observed"&&!source) {
    el("notice").textContent="Enter a follow-up and include a source for an observation.";
    return;
  }
  act("Saving follow-up…",async()=>{
    const {thread,decision}=state.chat;
    state.chat=await rpc("append",{thread,decisionId:decision.id,id:updateId,kind,text,source});
  });
};
el("critique").onclick=async()=>{
  if(pending||working) return;
  const {thread,decision}=state.chat;
  pending={thread,id:decision.id};
  render();
  try {
    const reply=await rpc("critique",{thread,decisionId:decision.id});
    // Busy is shared across chats, decision IDs are scoped to a thread.
    state.chat.busy=reply.busy;
    if(state.chat.thread===thread&&state.chat.decision?.id===decision.id) state.chat.critique=reply.critique;
  } catch(error) {
    // Read back an uncertain attempt without repeating inference.
    const saved=await rpc("status",{thread}).catch(()=>null);
    if(saved) state.chat.busy=saved.chat.busy;
    if(state.chat.thread===thread&&state.chat.decision?.id===decision.id) {
      if(saved?.chat.decision?.id===decision.id) {
        state.chat.critique=saved.chat.critique;
      }
      el("notice").textContent="Your decision is saved. "+error.message;
    }
  } finally {
    pending=undefined;
    render();
  }
};
el("compare").onclick=()=>!hasDraft()&&act("Waiting for Pi…",async()=>{
  const thread=state.chat.thread;
  try {
    state.chat=await rpc("ask",{thread,text:selection().evidence,id:crypto.randomUUID(),benchmark:true});
  } catch(error) {
    // A failed answer can leave a durable first turn. Never resend to reconcile.
    const saved=await rpc("status",{thread}).catch(()=>null);
    if(saved) state=saved;
    throw error;
  }
  el("case").open=false;
});
el("record").onclick=()=>{
  const note=el("note").value.trim();
  if(!note) { el("notice").textContent="Write a note before saving."; return; }
  act("Saving private note…",async()=>{
    const {thread,entries}=state.chat;
    state.chat=await rpc("review",{thread,id:entries[0].id,note});
    notes=undefined;
    drafts.delete(thread);
  });
};
el("prev").onclick=()=>load(state.chat.thread-1);
el("next").onclick=()=>load(state.chat.thread+1);
el("new").onclick=()=>act("Opening chat…",async()=>{state.chat=await rpc("new",{thread:state.chat.thread}); notes=undefined;});
document.querySelector("form").onsubmit=event=>{
  event.preventDefault();
  const text=el("message").value.trim();
  if(!text||el("send").disabled||hasDraft()) return;
  act("Waiting for Pi…",async()=>{
    state.chat=await rpc("ask",{thread:state.chat.thread,text,id:crypto.randomUUID()});
    el("message").value="";
  });
};
el("open").onclick=()=>act("Starting Roam…",async()=>{
  const recover=state.roam.interrupted;
  if(recover&&!confirm("Changes after the last save were lost. Continue from the last available state?")) return;
  const result=await rpc("open",{recover});
  location.assign(result.path);
});
el("save").onclick=()=>act("Saving Roam…",async()=>{state.roam=await rpc("save");});
${google ? controls : ""}
window.addEventListener("pageshow",()=>load());
</script></body></html>`, {
    headers: { ...privateHeaders, "Content-Type": "text/html; charset=utf-8",
      "Content-Security-Policy": `default-src 'none'; script-src 'nonce-${nonce}'; style-src 'nonce-${nonce}'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'` },
  });
}
