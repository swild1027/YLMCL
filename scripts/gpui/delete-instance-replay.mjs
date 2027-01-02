// Reproduce a slow physical deletion without touching an existing game.
// The replay editor and every test instance live under a new disposable profile.
import assert from "node:assert/strict";
import { mkdir, readdir, readFile, writeFile, stat } from "node:fs/promises";
import { join } from "node:path";
import { playerReplay } from "./player-replay.mjs";

const {app, root, player, click, controls, wait, call, shot} = await playerReplay("installed");
const pause=ms=>call("pause",{ms});
const current=async id=>(await controls()).find(c=>c.id===id);
try {
  const id=(await player()).selected;
  assert.match(id,/^i-[0-9a-f-]+$/);
  const [folder]= (await readdir(root)).filter(n=>n.startsWith("ylmcl-ui-replay-"));
  assert(folder);
  const instances=join(root,folder,"instances");
  const target=join(instances,id);
  const diff=(await readdir(instances)).find(n=>n!==id && /^i-[0-9a-f-]+$/.test(n));
  assert(diff);
  const neighbor=join(instances,diff,"instance.json");
  const initial=await readFile(neighbor);
  const assets=join(target,"game","config","demo-assets");
  await mkdir(assets,{recursive:true});
  const count=Number(process.argv[5] ?? 7200);
  assert(Number.isInteger(count) && count>0 && count<=30000);
  for(let j=0;j<count;j+=16) {
    await Promise.all(Array.from({length:Math.min(16,count-j)},(_,k)=>writeFile(join(assets,"row-"+(j+k)+".txt"),"example",{flag:"wx"})));
  }
  await click("instance-library");
  await wait("library-more:"+id);
  await pause(350);
  const start=performance.now();
  await click("library-more:"+id);
  await pause(250);
  for (const key of ["up","enter"]) await call("press",{key});
  await wait("confirm-library-delete");
  for(let k=0;k<100;k++){
    const ok=await current("confirm-library-delete");
    if(ok && !ok.disabled) break;
    await pause(60);
  }
  const previewMs=Math.round(performance.now()-start);
  assert.notEqual((await current("confirm-library-delete")).disabled,true);
  assert((await current("library-delete-path")).label.includes(id));
  await shot("01-confirm");
  const submit=performance.now();
  await click("confirm-library-delete");
  await wait("library-delete-progress");
  for(let k=0;k<35 && (await current("confirm-library-delete"));k++) await pause(30);
  assert(!(await current("confirm-library-delete")));
  assert(!(await current("library-more:"+id)));
  assert((await current("library-delete-progress")).label.includes("正在"));
  const returnedMs=Math.round(performance.now()-submit);
  await shot("02-removing");
  // The neighbor must open before cleanup completes. Its editor must
  // survive delivery of the removal receipt for the first game.
  await click("choose-"+diff);
  await wait("back-instance");
  assert.equal((await player()).managed,diff);
  assert((await stat(target)).isDirectory());
  await shot("03-neighbor");
  for(let k=0;k<700;k++){
    const gone=await stat(target).then(()=>false,e=>{if(e.code==="ENOENT")return true;throw e;});
    if(gone)break;
    await pause(120);
  }
  await assert.rejects(stat(target),{code:"ENOENT"});
  const diskMs=Math.round(performance.now()-submit);
  await pause(300);
  assert.equal((await player()).managed,diff);
  assert.deepEqual(await readFile(neighbor),initial);
  await shot("04-complete");
  await click("back-instance");
  await wait("library-header");
  await pause(400);
  assert(!(await current("library-more:"+id)));
  assert(!(await current("library-delete-progress")));
  assert(await current("choose-"+diff));
  await shot("05-clean");
  console.log("PASS",JSON.stringify({count,previewMs,returnedMs,diskMs}));
} catch (error) {
  await shot("failed").catch(()=>{});
  console.error((await controls()).filter(c=>c.id?.includes("delete")).map(c=>[c.id,c.label,c.disabled]));
  throw error;
} finally {
  await app.close();
}
