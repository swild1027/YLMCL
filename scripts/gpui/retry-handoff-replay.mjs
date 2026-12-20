// Repair only the intentionally invalid pack in a disposable GPUI fixture.
// Replay a retry without visiting the library (which would refresh it).
import assert from "node:assert/strict";
import { mkdir, writeFile, copyFile, readFile, readdir } from "node:fs/promises";
import { join, resolve } from "node:path";
import { startReplay } from "./agent-client.mjs";
import { zip } from "./sample-zip.mjs";
const [binary,out]=process.argv.slice(2);
assert(binary && out);
const root = resolve(out);
await mkdir(root);
process.env.TEMP=process.env.TMP=process.env.APPDATA=root;
delete process.env.YLMCL_CURSEFORGE_API_KEY;
delete process.env.YLMCL_REPLAY_LIBRARY;
const app=await startReplay({binary,profile:"player",output:join(root,"trace")});
const call=async (op,fields={})=>{
  const reply=await app.send({op,...fields});
  assert(reply.ok,JSON.stringify(reply).slice(-460));
  return reply.result;
};
const id=id=>({by:"id",id});
const pause=ms=>call("pause",{ms});
const wait=(name,absent=false)=>call("wait_for",{target:id(name),absent,timeout_ms:4500});
const click=async name=>{await wait(name);return call("click",{target:id(name)})};
const state=()=>call("inspect",{query:"player-stage"});
const snap=async name=>{await pause(350);const shot=await call("screenshot");await copyFile(shot.path,join(root,name+".png"));};
try{
 await call("resize",{width:1040,height:760});
 await pause(600);
 if(process.argv.includes("--light")){
   await click("window-preferences");
   await click("外观");
   await wait("effects-guide");
   for(const [name,key,value] of [["轻量","preference","simple"],["浅色","color","light"]]){
     await call("click",{target:{by:"label",name}});
     for(let i=0;i<40 && (await state()).effects[key]!==value;i++) await pause(75);
     assert.equal((await state()).effects[key],value);
   }
   assert((await state()).effects.reduced);
   await click("player");
   await pause(400);
 }
 const initial=await state();
 const profiles=(await readdir(root)).filter(s=>s.startsWith("ylmcl-ui-replay-"));
 assert.equal(profiles.length,1);
 const data=join(root,profiles[0]);
 const path=join(data,"回放样本-损坏的整合包.mrpack");
 assert.equal(await readFile(path,"utf8"),"QA: intentionally invalid local archive");
 await click("download-tasks");
 await pause(480);
 const rows=(await call("inspect",{limit:120})).elements.filter(e=>e.label?.startsWith("查看任务："));
 assert.equal(rows.length,1);
 await click(rows[0].id);
 await wait("重试任务");
 await snap("failed");
 const problem=(await call("inspect",{limit:120})).elements;
 assert(problem.some(e=>e.id==="task-problem-heading" && e.label.includes("整合包可能不完整")));
 assert(!problem.some(e=>e.id==="task-error-raw" || e.id==="task-conflict-folder"));
 await click("task-error-details");
 await wait("task-error-raw");
 assert((await call("inspect",{limit:120})).elements.some(e=>e.id==="task-error-raw" && e.label.includes("EOCD")));
 await snap("details");
 await click("task-error-details");
 await wait("task-error-raw",true);
 const bytes=zip({
   "modrinth.index.json":Buffer.from(JSON.stringify({formatVersion:1,game:"minecraft",versionId:"retry",name:"晨间山谷",dependencies:{minecraft:"1.20.1"},files:[]})),
   "overrides/config/retry.txt":Buffer.from("new pack")
 });
 await writeFile(path,bytes);
 await click("重试任务");
 await wait("manage-completed");
 await snap("installed");
 assert.equal((await call("inspect",{limit:1})).notifications,0);
 const names=(await readdir(join(data,"instances"))).filter(n=>n.startsWith("pack-"));
 assert.equal(names.length,1);
 await click("manage-completed");
 await pause(700);
 await snap("managed");
 const next=await state();
 console.log(JSON.stringify({from:initial.page,to:next.page,selected:initial.selected,after:next.selected,game:names[0]}));
 assert.equal(next.page,"instance");
 assert.equal(next.managed,names[0]);
 await call("resize",{width:1040,height:1000});
 await click("toggle-instance-presentation");
 await pause(200);
 const scroll=async dy=>{
   await call("move",{target:{by:"point",x:.88,y:.54}});
   await call("scroll",{dx:0,dy});
   await pause(280);
 };

 await call("click",{target:{by:"label",name:"显示名称",role:"TextInput"}});
 await call("press",{key:"ctrl-a"});
 await call("type",{text:"晨间山谷"});
 await scroll(-850);
 await click("presentation-save");
 await wait("presentation-notice");
 await scroll(1900);
 await click("back-instance");
 await wait("manage-completed");
 const detail=(await call("inspect",{limit:120})).elements.find(e=>e.id==="task-title");
 assert(detail.label.includes("晨间山谷"),detail.label);
 await snap("renamed");
 await click("find-imported-game");
 await wait("library-play:"+names[0]);
 const marker="located-game:"+names[0];
 await wait(marker);
 await snap("library");
 const hits=(await call("inspect",{limit:130})).elements.filter(e=>e.id?.startsWith("located-game:"));
 assert.deepEqual(hits.map(e=>e.id),[marker]);
 await call("wait_for",{target:id(marker),state:"absent",timeout_ms:4000});
 await snap("settled");
 if(process.argv.includes("--light")) assert((await state()).effects.reduced);
 assert.equal((await call("inspect",{limit:1})).notifications,0);
 assert.equal((await state()).selected,initial.selected);
 assert.equal(next.selected,initial.selected);
 assert.deepEqual(await readFile(path),bytes);
 console.log("PASS folded ZIP error, retry, current name, transient target only, original home choice");
} catch(e){await snap("error").catch(()=>{});throw e}
finally{await app.close()}
