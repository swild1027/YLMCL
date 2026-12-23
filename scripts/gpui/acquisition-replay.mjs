// A full native route from a new profile to a real, loopback install receipt.
// The fixture never supplies an executable game, account or remote authorization.
import assert from "node:assert/strict";
import { mkdir, copyFile, writeFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { startReplay } from "./agent-client.mjs";
const [binary, output] = process.argv.slice(2);
assert(binary && output,"Pass a ui-replay executable and empty output path");
const root=resolve(output);
await mkdir(root);
process.env.YLMCL_REPLAY_LIBRARY="empty";
process.env.YLMCL_CURSEFORGE_API_KEY="";
process.env.APPDATA=root;
const app=await startReplay({binary,profile:"player",output:join(root,"app")});
const id=id=>({by:"id",id});
const call=async(op,args={})=>{
  const r=await app.send({op,...args});assert(r.ok,JSON.stringify(r));return r.result;
};
const click=name=>call("click",{target:id(name)});
const wait=(name,state="visible")=>call("wait_for",{target:id(name),state,timeout_ms:5000});
const pause=ms=>call("pause",{ms});
const facts=[];
async function frame(name) {
  const state=await call("inspect",{limit:140});
  assert(!state.active && !state.pressed);
  await pause(430);
  const picture=await call("screenshot");
  await copyFile(picture.path,join(root,name+".png"));
  facts.push({name,page:state.page,viewport:state.viewport});
  return state.elements;
}
try {
  await call("resize",{width:900,height:620});
  await wait("first-download");
  await click("first-download");
  await wait("latest:1.21.1");
  await frame("versions");
  await click("latest:1.21.1");
  await wait("create-install");
  const plan=await frame("plan");
  const install=plan.find(e=>e.id==="create-install");
  assert(install && !install.disabled && install.bounds.y+install.bounds.height<=620);
  await wait("retry-loader-1","absent");
  await click("loader-group-1");
  await wait("retry-loader-1");
  await frame("loader-unavailable");
  await click("loader-group-1");
  await click("create-install");
  await wait("launch-completed-game");
  await wait("task-instance", "absent");
  await wait("manage-completed");
  await frame("installed");
  // Removal is deliberately below stage details on a short window.
  const scroll = async dy => {
    await call("move",{target:{by:"point",x:0.72,y:0.65}});
    await call("scroll",{dx:0,dy});
    await pause(330);
  };
  await scroll(-1800);
  await wait("remove-record");
  await click("remove-record");
  await wait("keep-task");
  await click("keep-task");
  await wait("confirm-remove-task","absent");
  await scroll(1800);
  await wait("launch-completed-game");
  await click("player");
  await wait("play");
  await call("wait_for",{target:{by:"label",name:"启动游戏",role:"Button"},timeout_ms:5000});
  await pause(300);
  await frame("ready");
  await call("resize",{width:1120,height:760});
  await click("game-catalog");
  await click("模组");
  await wait("search-resources");
  await call("click",{target:{by:"label",name:"搜索模组",role:"TextInput"}});
  await call("type",{text:"memoryprobe"});
  await click("search-resources");
  await wait("modrinth-v2:memoryprobe");
  await frame("search");
  await click("modrinth-v2:memoryprobe");
  await wait("file:memoryfile");
  await frame("project");
  await click("file:memoryfile");
  await wait("confirm-file","disabled");
  await frame("incompatible");
  await click("cancel-file");
  await wait("confirm-file","absent");
  await pause(350);
  await click("resource-back");
  await wait("modrinth-v2:memoryprobe");
  await frame("results-restored");
  await writeFile(join(root,"evidence.json"),JSON.stringify(facts,null,2));
  console.log("PASS 900x620 plus 1120x760, optional loader failure, installation, keep receipt, home, incompatible target, cancel and return");
} finally { await app.close(); }
