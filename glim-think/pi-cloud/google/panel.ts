import { model, provider } from "./provider";
import { agenda } from "./target";

export const panel = `<details id="google">
<summary>Google Cloud · Pi Roam</summary>
<p>Use ${model} on the approved project. This is metered separately from Google AI Ultra.</p>
<nav><button id="google-status">Show limits</button><button id="google-check">Check permission</button>
<button id="google-stop">Stop Google</button></nav>
<p class="quiet">Checking permission sends no prompt. Stop cancels pending approvals for every agent.</p>
<p id="google-summary" role="status"></p>
<button id="google-ledger">Nickel advice receipts</button>
<button id="google-next" hidden>Next receipts</button>
<div id="google-receipts" role="status" style="overflow-wrap:anywhere"></div>
<div id="google-form" hidden>
<label>Agent budget <select id="google-agent"></select></label>
<p id="google-limit" class="quiet"></p>
<label>Public question only<textarea rows="5" maxlength="4096" id="google-text"></textarea></label>
<button id="google-brief">Use public nickel brief</button>
<p>Open Roam first. Approve one question, then paste the command into a fresh Roam chat using
<strong>rhizo-google · ${model}</strong>. Sending it may incur charges. Keep private material out.</p>
<button id="google-approve">Approve one metered request</button>
<label id="google-result" hidden>Copy this command into Roam<textarea rows="5" readonly id="google-command"></textarea></label>
</div>
<p id="google-notice" role="status"></p></details>`;

// Included only when the Worker has a valid policy and credential binding.
export const controls = `
const googleNotice=el("google-notice");
const googleCall=(action,args={})=>rpc("google",{action,...args});
const dollars=value=>"$"+(value/1e6).toFixed(6);
const googleLedger=after=>act("Checking receipts…",async()=>{
  const page=await googleCall("ledger",{agenda:"${agenda}",after});
  const list=el("google-receipts");
  list.textContent=page.agenda+(page.items.length?" · Model advice only":" · No packet attempts");
  for(const item of page.items){
    const p=document.createElement("p");
    p.textContent=item.agent+" · "+item.outcome+" · "+dollars(item.micros)+" used or held · "+
      new Date(item.startedAt).toLocaleString()+" · Task "+item.task+" · Packet "+item.packet;
    list.append(p);
  }
  el("google-next").hidden=!page.next;
  el("google-next").onclick=()=>googleLedger(page.next);
});
el("google-ledger").onclick=()=>googleLedger();
const clearCommand=()=>{
  el("google-result").hidden=true;
  el("google-command").value="";
  googleNotice.textContent="";
};
el("google-status").onclick=()=>act("Checking limits…",async()=>{
  clearCommand();
  el("google-form").hidden=true;
  const s=await googleCall("status");
  el("google-summary").textContent=(s.stopped?"Stopped":s.mode==="enabled"?"Enabled":"Permission check only")+
    " · "+s.total.attempts+" attempts · "+dollars(s.total.micros)+" of "+dollars(s.budgetMicros)+
    " used or held · expires "+new Date(s.expiresAt).toLocaleString();
  if(s.stopped||s.mode!=="enabled"||s.packet) return;
  const select=el("google-agent");
  select.replaceChildren(...s.agents.map(a=>new Option(a.agent,a.agent)));
  select.onchange=()=>{
    clearCommand();
    const a=s.agents[select.selectedIndex];
    const allowed=s.budgetMicros-s.total.micros>=s.hold&&a.budgetMicros-a.used.micros>=s.hold&&
      s.total.attempts<s.attempts&&a.used.attempts<a.attempts;
    el("google-limit").textContent=dollars(a.used.micros)+" of "+dollars(a.budgetMicros)+" used or held. "+
      (allowed?"One request reserves up to "+dollars(s.hold)+".":"Limit reached. Refresh after any active requests finish.");
    el("google-approve").disabled=!allowed;
  };
  select.onchange();
  el("google-form").hidden=false;
});
el("google-check").onclick=()=>act("Checking Google permission…",async()=>{
  clearCommand();
  await googleCall("probe");
  googleNotice.textContent="Prediction permission confirmed. Billing and model availability remain unchecked.";
});
el("google-stop").onclick=()=>{
  if(!confirm("Stop Google for all agents until a new approved release? Dispatched requests may still be charged.")) return;
  act("Stopping Google…",async()=>{
    clearCommand();
    await googleCall("stop");
    el("google-form").hidden=true;
    el("google-summary").textContent="Google stopped for all agents.";
  });
};
el("google-text").oninput=clearCommand;
el("google-brief").onclick=()=>{ clearCommand(); el("google-text").value=brief; };
el("google-approve").onclick=()=>act("Preparing one use…",async()=>{
  clearCommand();
  const text=el("google-text").value.trim(),agent=el("google-agent").value;
  if(!text||!state?.roam.activeUntil||state.roam.activeUntil<=Date.now()) throw Error("Open Roam, then refresh this page and enter a public question.");
  const result=await googleCall("approve",{provider:"${provider}",model:"${model}",agent,text});
  if(text!==el("google-text").value.trim()||agent!==el("google-agent").value) return;
  el("google-command").value=result.command;
  el("google-result").hidden=false;
  googleNotice.textContent="Use once before "+new Date(result.until).toLocaleTimeString()+" or the end of this Roam session.";
});
`;
