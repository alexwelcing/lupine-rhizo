import { benchmark } from "./benchmark";
import { privateHeaders } from "./common";

export function consolePage() {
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
<summary>Compare nickel elastic constants · Foiles vs Mishin</summary>
<p id="snapshot"></p>
<nav><button id="compare">Send comparison to Pi</button><button id="copy">Copy public brief for Roam</button></nav>
<p class="quiet" id="copied" role="status">Paste the brief into Roam for a separate review. Only sending starts inference.</p>
</details>
<div id="log" role="log"></div>
<div id="review" hidden>
<strong>Private research note · Ni elasticity</strong>
<p class="quiet">Pi’s first reply is advice only. Saving once attaches your note to that reply without sending it to either model or changing research status.</p>
<div id="draft"><label for="note">Which potential would you check next, and what would change your choice?</label>
<textarea id="note" rows="3" maxlength="1000"></textarea>
<button id="record">Save final note</button></div>
<div id="decision" tabindex="-1"></div>
</div>
<form><textarea id="message" required maxlength="4096" rows="4" aria-label="Message" placeholder="Ask Pi a question…" disabled></textarea>
<span class="quiet" id="count"></span><button class="primary" id="send" disabled>Send to Pi</button></form>
<p class="quiet">Pi saves each turn privately. Sending a message uses Workers AI. Each app allows up to 24 model attempts per hour.</p>
</section>
<aside>
<div class="bar"><h2>Pi Roam</h2><button id="refresh">Refresh</button></div>
<p id="state"></p>
<dl><dt>Last saved</dt><dd id="saved">Checking…</dd></dl>
<nav><button id="open" class="primary" disabled>Open Roam</button><button id="save" disabled>Save and stop</button></nav>
<p>Roam runs in a private container for up to 30 minutes. Opening it starts metered compute. Pi and Roam keep separate conversations.</p>
<p>Return here to save and stop Roam. A clean stop saves its conversation databases. An unexpected stop loses changes since the last save. Files and uploads are temporary.</p>
<p>Keep credentials and sensitive files out of this pilot.</p>
</aside></div>
</main>
<script nonce="${nonce}">
const el = id => document.getElementById(id);
const brief = ${JSON.stringify(benchmark).replaceAll("<", "\\u003c")};
let state, notes, working = false;
const drafts = new Map();
el("note").oninput=()=>drafts.set(state.chat.thread,el("note").value);
el("copy").onclick=async()=>{
  try {
    await navigator.clipboard.writeText(el("snapshot").textContent);
    el("copied").textContent="Public brief copied. Open Roam and paste it into a new conversation.";
  } catch {
    el("copied").textContent="Clipboard unavailable. Select and copy the public brief above.";
  }
};
async function rpc(name, body={}) {
  const response = await fetch("/rhizo/"+name,{method:"POST",redirect:"error",headers:{"Content-Type":"application/json"},body:JSON.stringify(body)});
  if(!response.ok) throw new Error(response.status===429?"Limit reached. Wait before sending again.":response.status===409?"The session changed. Refresh to check its state.":"Request failed. Refresh to check what was saved.");
  return response.json();
}
function showBrief(text) {
  const target=el("snapshot");
  target.replaceChildren();
  for(const [index,part] of text.split(/(https:\\/\\/github\\.com\\/alexwelcing\\/lupine-rhizo\\/blob\\/[0-9a-f]{40}\\/nist_benchmark\\.csv#L[0-9]+-L[0-9]+)/).entries()) {
    if(index%2===0) { target.append(part); continue; }
    const link=document.createElement("a");
    link.href=link.textContent=part;
    link.target="_blank";
    link.rel="noopener noreferrer";
    target.append(link);
  }
}
function render() {
  if(!state) return;
  const {chat,roam} = state;
  const active=chat.thread===chat.current;
  const blocked=chat.entries.some(row=>!row.answer);
  el("thread").textContent="Chat "+chat.thread+" of "+chat.current;
  el("prev").disabled=working||chat.thread<=1;
  el("next").disabled=working||active;
  el("new").disabled=working||chat.busy||!active||!chat.entries.length;
  el("send").disabled=el("message").disabled=working||!active||chat.busy||blocked||chat.entries.length>=24;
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
      button.textContent="Chat "+item.thread+" · Ni elasticity · "+new Date(item.savedAt).toLocaleString()+"\\n"+item.preview;
      button.disabled=working;
      button.onclick=async()=>{
        await load(item.thread);
        if(!notes) el("decision").focus();
      };
      el("items").append(button);
    }
  }
  const first=chat.entries[0];
  const reviewed=first?.benchmark;
  el("case").hidden=!!first&&!reviewed;
  el("compare").hidden=!!first;
  el("compare").disabled=el("send").disabled;
  showBrief(reviewed?first.text:brief);
  el("review").hidden=!reviewed;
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
el("compare").onclick=()=>act("Waiting for Pi…",async()=>{
  state.chat=await rpc("ask",{thread:state.chat.thread,text:brief,id:crypto.randomUUID(),benchmark:true});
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
  if(!text||el("send").disabled) return;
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
window.addEventListener("pageshow",()=>load());
</script></body></html>`, {
    headers: { ...privateHeaders, "Content-Type": "text/html; charset=utf-8",
      "Content-Security-Policy": `default-src 'none'; script-src 'nonce-${nonce}'; style-src 'nonce-${nonce}'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'` },
  });
}
