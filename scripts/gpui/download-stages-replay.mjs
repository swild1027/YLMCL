// Controlled ZIP with its own loopback file source. No public service or player profile.
import { startReplay } from "./agent-client.mjs";
import { zip } from "./sample-zip.mjs";
import assert from "node:assert/strict";
import { createServer } from "node:http";
import { createHash } from "node:crypto";
import { mkdir, writeFile, unlink } from "node:fs/promises";
import { join, resolve } from "node:path";
const [binary, output]=process.argv.slice(2);
assert(binary && output);
const root=resolve(output);
await mkdir(root);
process.env.YLMCL_REPLAY_LIBRARY="one";
const artifacts=Array.from({length:32},(_,i)=>Buffer.alloc(32768,i+1));
let requests=0;
const server=createServer((req,res)=>{
  const data=artifacts[Number(req.url.slice(1))];
  if (!data) return res.writeHead(404).end();
  requests++;
  res.writeHead(200,{"Content-Length":data.length,"Content-Type":"application/octet-stream"});
  setTimeout(()=>res.end(data),650);
});
await new Promise(ok=>server.listen(0,"127.0.0.1",ok));
let app;
const owned=[];
const hits=[];
try {
  const trace=join(root,"replay");
  app=await startReplay({binary,profile:"player",output:trace});
  const files=join(trace,"drop-samples");
  await mkdir(files);await writeFile(join(files,".ylmcl-test-root"),"");
  const call=async(op,fields={})=>{
    const r=await app.send({op,...fields}); assert(r.ok,JSON.stringify(r).slice(-320)); return r.result;
  };
  const id=id=>({by:"id",id});
  const wait=(key,absent=false)=>call("wait_for",{target:id(key),timeout_ms:5000,absent});
  const pause=ms=>call("pause",{ms});
  const click=key=>call("click",{target:id(key)});
  const manifest={formatVersion:1,game:"minecraft",versionId:"1",name:"林海远行",dependencies:{minecraft:"1.21.1"},
    files:artifacts.map((body,i)=>({path:"mods/forest-"+i+".jar",fileSize:body.length,
      hashes:{sha1:createHash("sha1").update(body).digest("hex")},
      downloads:["http://127.0.0.1:"+server.address().port+"/"+i]}))};
  await call("resize",{width:1160,height:800});
  for(const round of [1,2]){
    const name="林海远行-"+round+".mrpack";
    const entries={"modrinth.index.json":JSON.stringify({...manifest,name:"林海远行 · "+round})};
    for(let i=0;i<3200;i++) entries["overrides/config/tree-"+i+".cfg"]="sample-"+i;
    await writeFile(join(files,name),zip(entries),{flag:"wx"});
    owned.push(join(files,name));
    await call("file_drop",{action:"shell",names:[name]});
    await wait("pack-install"); await pause(400); await click("pack-install");
    await wait("pack-install",true);
    await wait("back-to-tasks");
    await wait("stage-meter-extracting_overrides");
    await pause(800);
    await call("screenshot");
    for(let i=0;i<100;i++){
      const el=(await call("inspect",{limit:100})).elements;
      if(el.some(x=>x.id==="manage-completed")) break;
      await pause(220);
    }
    await call("screenshot");await wait("manage-completed");
    const elements=(await call("inspect",{limit:100})).elements;
    assert(elements.some(e=>e.id==="stage-meter-extracting_overrides"&&e.label.includes("3200 / 3200")));
    assert(elements.some(e=>e.id==="stage-meter-processing_files"&&e.label.includes("32 / 32")));
    const count=elements.find(e=>e.id==="cache-hit-count").label.match(/命中\s*(\d+)/);
    assert(count);
    hits.push(Number(count[1]));
    console.log({round,requests,cacheHits:hits.at(-1)});
    assert.equal(requests,artifacts.length);
  }
  assert(hits[1]>=artifacts.length);
}finally{
  server.closeAllConnections();server.close();
  await app?.close();
  for(const file of owned) await unlink(file);
}
