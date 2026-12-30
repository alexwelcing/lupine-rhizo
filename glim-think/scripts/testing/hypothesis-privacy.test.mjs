// Only synthetic data and the local packaged Worker. No remote D1, provider or Access login.
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { convertV4MiniflareOptions, Miniflare, Response } from "miniflare";
import { unstable_splitSqlQuery } from "wrangler";

const author = "private-author-marker", pointer = "private-link-marker";
const id = "h_lam_consistency_Cu", title = "MACE+CHGNet+Orb agree on Cu elastic constants";
const metadata = { agent_id: author, evidence_ids: JSON.stringify([pointer]) };
const paths = ["/hypotheses", "/hypotheses/" + id, "/feed/hypotheses", "/evidence/recent?kind=hypothesis", "/evidence/recent"];

async function fixture(t) {
  const secret = randomUUID(), outbound = [];
  const worker = new Miniflare(convertV4MiniflareOptions({
    cf: false, modules: true, scriptPath: ".wrangler/ci-build/server.js",
    compatibilityDate: "2026-04-25", compatibilityFlags: ["nodejs_compat"],
    d1Databases: ["LEDGER"], bindings: { INTERNAL_TASK_TOKEN: secret },
    outboundService() { outbound.push(1); return new Response(null, { status: 403 }); },
  }));
  t.after(async () => { await worker.dispose(); assert.deepEqual(outbound, []); });
  const db = await worker.getD1Database("LEDGER");
  for (const file of ["0001_hypotheses", "0004_claims"]) {
    const sql = unstable_splitSqlQuery(readFileSync("migrations/" + file + ".sql","utf8"));
    await db.batch(sql.map(s => db.prepare(s)));
  }
  await db.prepare("CREATE TABLE coordination_traces(trace_id,agent_class,intent,strategy,coordination_outcome,winner_provider,baseline_provider,coordination_hit,cost_tokens,latency_ms,created_at)").run();
  await db.prepare("INSERT INTO hypotheses(id,title,status,confidence,evidence_ids,agent_id,created_at,updated_at) VALUES(?,?,'testing',0.8,?,?,'2026-01-01','2026-01-01')")
    .bind(id,title,metadata.evidence_ids,author).run();
  async function call(path, { method="GET", body, expected=200, internal=false, headers={} }={}) {
    const r = await worker.dispatchFetch("https://fixture.invalid" + path, {
      method, headers: { "Content-Type":"application/json", ...(internal && {"X-Internal-Token":secret}), ...headers },
      body: body === undefined ? undefined : typeof body === "string" ? body : JSON.stringify(body),
    });
    assert.equal(r.status,expected,path + " HTTP " + r.status);
    const raw = await r.text();
    assert.ok(![author,pointer,secret].some(value => raw.includes(value)), "unexpected metadata at " + path);
    return r.headers.get("content-type")?.includes("json") ? JSON.parse(raw) : raw;
  }
  return {db,call};
}

test("hypothesis metadata stays off public responses, including privileged requests to public paths",async t=>{
  const {call,db}=await fixture(t);
  for(const path of paths) {
    for(const opts of [{},{internal:true},{headers:{"X-Internal-Token":"invalid","Cf-Access-Authenticated-User-Email":"fixture@example.invalid"}}]) {
      const data=await call(path,opts);
      const row=Array.isArray(data) ? data.find(h=>h.id===id) : data.hypotheses?.find(h=>h.id===id) ?? data;
      assert.equal(row.id,id);
      assert.equal(row.title,title);
      assert.equal(row.test_name,"elastic_spread");
      assert.equal(row.confidence,null);
      assert.equal(row.status,"testing");
      assert.equal("agent_id" in row || "evidence_ids" in row,false);
      if(path==="/hypotheses/"+id) assert.equal(row.latest_test,null);
    }
  }
  await call("/workspace/model-console",{expected:403});
  await call("/workspace/model-console",{internal:true,headers:{Origin:"https://other.invalid"},expected:403});
  await call("/workspace/model-console",{internal:true});
  const created=await call("/hypotheses",{method:"POST",expected:201,internal:true,
    body:{id:"new-fixture",title:"Synthetic",status:"proposed",...metadata}});
  assert.equal(created.id,"new-fixture");
  const updated=await call("/hypotheses/new-fixture",{method:"PATCH",internal:true,body:{status:"testing",evidence_ids:metadata.evidence_ids}});
  assert.equal(updated.status,"testing");
  assert.deepEqual(await db.prepare("SELECT agent_id,evidence_ids FROM hypotheses WHERE id='new-fixture'").first(),metadata);
});

test("public knowledge routes protect preexisting hypothesis tags, links, content and search before sync",async t=>{
  const {call,db}=await fixture(t);
  const root="/knowledge/library";
  await call(root);
  const concept="hypotheses/"+id;
  await db.prepare("INSERT INTO knowledge_documents(concept_id,type,title,description,tags_json,body_md,source_kind,source_id) VALUES(?,'Research Hypothesis',?,'Status testing.',?,?,'hypothesis',?)")
    .bind(concept,title,JSON.stringify(["hypothesis","agent:"+author]),"- Agent: "+author+"\n- ["+pointer+"](/claims/"+pointer+".md)",id).run();
  await db.prepare("INSERT INTO knowledge_documents(concept_id,type,title,body_md) VALUES('claims/fixture','claim','Public claim','Public fixture')").run();
  await db.prepare("INSERT INTO knowledge_edges(from_concept_id,to_concept_id,edge_kind,label) VALUES(?,'claims/fixture','markdown_link',?)").bind(concept,pointer).run();
  assert.equal((await call(root+"?q="+pointer)).count,0);
  assert.equal((await call(root+"?tag=agent:"+author)).count,0);
  assert.equal((await call(root+"?q=elastic")).count,1);
  assert.equal((await call(root+"?q=Public")).count,1);
  await db.prepare("INSERT INTO knowledge_edges(from_concept_id,to_concept_id,edge_kind,label) VALUES('claims/fixture',?,'markdown_link','published')").bind(concept).run();
  const graph=await call(root+"/graph");
  assert.deepEqual(graph.edges.map(e=>[e.source,e.target,e.label]),[["claims/fixture",concept,"published"]]);
  assert.deepEqual(graph.nodes.find(n=>n.id===concept).tags,["hypothesis"]);
  const file=root+"/okf/concept?concept_id="+encodeURIComponent(concept);
  assert.match(await call(file),/elastic_spread/);
  assert.match(JSON.stringify(await call(root+"/okf")),/Public fixture/);
  assert.ok((await db.prepare("SELECT body_md FROM knowledge_documents WHERE concept_id=?").bind(concept).first("body_md")).includes(pointer));
  await call(root+"/sync",{method:"POST",body:{},expected:403});
  assert.ok((await call(root+"/sync",{method:"POST",body:{},internal:true})).upserted>0);
  assert.match(await call(file),/elastic_spread/);
  const materialized=await db.prepare("SELECT tags_json,body_md FROM knowledge_documents WHERE concept_id=?").bind(concept).first();
  assert.doesNotMatch(JSON.stringify(materialized),/private-(author|link)-marker/);
  assert.deepEqual(await db.prepare("SELECT agent_id,evidence_ids FROM hypotheses WHERE id=?").bind(id).first(),metadata);
});

test("hypothesis parsing and storage failures return fixed error text",async t=>{
  const {call,db}=await fixture(t);
  await call("/hypotheses/"+id,{method:"PATCH",internal:true,body:"{"+pointer,expected:400});
  await db.prepare("CREATE TRIGGER reject_fixture BEFORE UPDATE ON hypotheses BEGIN SELECT RAISE(ABORT,'private-link-marker'); END").run();
  await call("/hypotheses/"+id,{method:"PATCH",internal:true,body:{status:"testing"},expected:500});
});

test("hidden outgoing links cannot displace a public citation at the graph cutoff",async t=>{
  const {call,db}=await fixture(t);
  const path="/knowledge/library/graph?limit=2";
  await call(path);
  const concept="hypotheses/"+id;
  await db.prepare("INSERT INTO knowledge_documents(concept_id,type,title) VALUES(?,'other',?),('claims/fixture','claim','Public fixture')")
    .bind(concept,title).run();
  await db.prepare("INSERT INTO knowledge_edges(from_concept_id,to_concept_id,label,created_at) VALUES('claims/fixture',?,'published','2026-01-01')").bind(concept).run();
  const before=await call(path);
  assert.equal(before.edges.length,1);
  // Simulate eight newer distinct links in an old generated document.
  await db.batch(Array.from({length:8},(_,i)=>db.prepare("INSERT INTO knowledge_edges(from_concept_id,to_concept_id,label,created_at) VALUES(?,?,?,'2026-01-02')")
    .bind(concept,"claims/old-"+i,pointer)));
  const after=await call(path);
  assert.deepEqual(after.nodes,before.nodes);
  assert.deepEqual(after.edges,before.edges);
});

test("the public research graph retains only resolved claim references",async t=>{
  const {call,db}=await fixture(t);
  await db.prepare("INSERT INTO claims(claim_id,claim_type,claim_data,created_at) VALUES('public-claim','Fixture','{}','2026-01-01')").run();
  await db.prepare("UPDATE hypotheses SET evidence_ids=? WHERE id=?").bind(JSON.stringify([pointer,"public-claim"]),id).run();
  const graph=await call("/graph.json");
  assert.deepEqual(graph.edges.filter(e=>e.source===id).map(e=>[e.kind,e.target]),[["evidenced_by","public-claim"]]);
});
