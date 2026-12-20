// Settings > library > quick jump to another settings section. Back should
// return to the exact visit and should never repeat an action.
import assert from "node:assert/strict";
import { mkdir, copyFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { startReplay } from "./agent-client.mjs";
const [binary,out]=process.argv.slice(2);
assert(binary && out);
const root=resolve(out);
await mkdir(root);
process.env.TEMP=process.env.TMP=process.env.APPDATA=root;
delete process.env.YLMCL_CURSEFORGE_API_KEY;
process.env.YLMCL_REPLAY_LIBRARY="empty";
const app=await startReplay({binary,profile:"player",output:join(root,"trace")});
const call=async(op,fields={})=>{
  const r=await app.send({op,...fields});
  assert(r.ok,JSON.stringify(r).slice(-460));
  return r.result;
};
const id=id=>({by:"id",id});
const pause=ms=>call("pause",{ms});
const wait=(name,absent=false)=>call("wait_for",{target:id(name),absent,timeout_ms:4500});
const click=async name=>{await wait(name);return call("click",{target:id(name)})};
const snap=async name=>{await pause(450);const shot=await call("screenshot");await copyFile(shot.path,join(root,name+".png"));};
const guideY=async()=> (await call("inspect",{limit:160})).elements
  .find(e=>e.id==="effects-guide").bounds.y;
try{
  await call("resize",{width:980,height:620});
  await click("window-preferences");
  await click("外观");
  await wait("effects-guide");
  await pause(300);
  const top=await guideY();
  await call("move",{target:{by:"point",x:.71,y:.66}});
  await call("scroll",{dx:0,dy:-126});
  await snap("first");
  const before=await guideY();
  assert(before<top-20, "the test must scroll the actual content");
  await click("instance-library");
  await wait("library-search");
  await call("press",{key:"ctrl-k"});
  await pause(300);
  await call("type",{text:"存储"});
  await pause(300);
  await call("press",{key:"enter"});
  await wait("storage-modes-guide");
  await snap("later");
  await click("nav-back");
  await wait("library-search");
  await click("nav-back");
  await snap("back");
  await wait("effects-guide");
  const after=await guideY();
  console.log(JSON.stringify({top,before,after}));
  assert(Math.abs(after-before)<=1, "Back lost the reading position");
  await click("nav-forward");
  await wait("library-search");
  await click("nav-forward");
  await wait("storage-modes-guide");
  await snap("forward");
  console.log("PASS settings sections and library both ways through quick navigation");
} finally {await app.close()}
