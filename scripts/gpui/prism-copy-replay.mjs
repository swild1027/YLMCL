// Real discovery and task controller with tiny disposable local folders.
// No user content, downloads, launcher commands, installers or game launches.
import assert from "node:assert/strict";
import { mkdir,copyFile,writeFile } from "node:fs/promises";
import { join,resolve } from "node:path";
import { startReplay } from "./agent-client.mjs";
const [binary,path,...rest]=process.argv.slice(2);
assert(binary && path && !rest.length);
const root=resolve(path);
await mkdir(root);
process.env.APPDATA=join(root,"appdata");
await mkdir(process.env.APPDATA);
process.env.YLMCL_REPLAY_LIBRARY="recovery";
delete process.env.YLMCL_CURSEFORGE_API_KEY;
const evidence=[];
async function exercise(blocked){
  process.env.YLMCL_REPLAY_PRISM=blocked?"command":"ordinary";
  const app=await startReplay({binary,profile:"player",output:join(root,blocked?"incompatible":"supported")});
  const id=id=>({by:"id",id});
  const send=async(op,args={})=>{
    const r=await app.send({op,...args});
    assert(r.ok,JSON.stringify(r));
    return r.result;
  };
  const wait=(key,absent=false)=>send("wait_for",{target:id(key),timeout_ms:5000,absent});
  const click=key=>send("click",{target:id(key)});
  const pause=ms=>send("pause",{ms});
  const controls=async()=>(await send("inspect",{limit:160})).elements;
  const state=async()=>await send("inspect",{query:"player-stage"});
  const settle=async()=>{
    await pause(250);
    await send("move",{target:{by:"point",x:.17,y:.11}});
    await pause(330);
  };
  const capture=async label=>{
    await settle();
    const s=await state();
    assert(!s.active && !s.pressed);
    const file=await send("screenshot");
    await copyFile(file.path,join(root,label+".png"));
    evidence.push({label,width:file.width,height:file.height});
  };
  try {
    await send("resize",{width:900,height:620});
    await wait("first-library");
    await click("first-library");
    await wait("scan-folder");
    await click("scan-folder");
    await wait("result-copy");
    await click("result-copy");
    await settle();
    const found=(await controls()).find(e=>e.id?.startsWith("copy-prism:"));
    assert(found && found.id.includes("苔原"));
    await click(found.id);
    if(blocked){
      await wait("prism-fallback");
      await capture("01-external");
      assert(!(await controls()).some(e=>e.id==="confirm-prism-copy"));
      await click("cancel-prism-copy");
      await wait("cancel-prism-copy",true);
      assert.equal((await state()).selected,null);
      return;
    }
    await wait("confirm-prism-copy");
    await capture("02-review");
    await click("prism-files");
    await capture("03-files");
    const submit=async()=>(await controls()).find(e=>e.id==="confirm-prism-copy");
    const bounds=(await submit()).bounds;
    assert(bounds.y>=0 && bounds.y+bounds.height<=620);
    await click("cancel-prism-copy");
    await wait("cancel-prism-copy",true);
    await settle();
    assert.equal((await state()).selected,null);
    await click(found.id);
    await wait("confirm-prism-copy");
    await settle();
    await click("prism-copy-name");
    await send("press",{key:"ctrl-a"});
    await send("press",{key:"backspace"});
    await pause(160);
    assert.equal((await submit()).disabled,true);
    await send("type",{text:"苔原新旅程"});
    await capture("04-rename");
    assert(!(await submit()).disabled);
    await click("confirm-prism-copy");
    await wait("confirm-prism-copy",true);
    await wait("find-imported-game");
    await capture("05-receipt");
    const receipt=await controls();
    const notice=receipt.find(e=>e.id==="pack-launch-notice")?.label;
    assert(notice?.includes("内存、JVM 参数"),notice);
    assert(!/Java 路径|fixture\.private|do-not-show|ignored/.test(notice));
    assert(receipt.some(e=>e.id==="task-title"&&e.label==="苔原新旅程"));
    assert(!receipt.some(e=>e.id==="launch-completed-game"));
    await click("find-imported-game");
    await wait("library-search");
    await capture("06-library");
    const installed=(await controls()).filter(e=>e.id?.startsWith("library-play:"));
    assert.equal(installed.length,1);
    assert.equal(installed[0].label,"安装游戏 苔原新旅程");
    assert(!(await controls()).some(e=>e.id==="scan-folder"));
  } finally {
    await app.close();
  }
}
await exercise(true);
await exercise(false);
await writeFile(join(root,"checks.json"),JSON.stringify({blocked:true,cancelled:true,prepared:1,started:0,frames:evidence},null,2));
console.log("PASS Prism recognition, incompatible command, cancellation, rename, explicit copy and prepared-game receipt");
