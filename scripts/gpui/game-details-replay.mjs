// The fixtures contain two same-title world folders. No OS prompts, no user data.
import assert from "node:assert/strict";
import { copyFile, mkdir, writeFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { startReplay } from "./agent-client.mjs";
const [binary, output] = process.argv.slice(2);
assert(binary && output, "Pass the replay executable and an unused evidence folder");
const root=resolve(output);
await mkdir(root);
process.env.APPDATA=join(root,"appdata");
await mkdir(process.env.APPDATA);
process.env.YLMCL_REPLAY_LIBRARY="installed";
delete process.env.YLMCL_CURSEFORGE_API_KEY;
const app=await startReplay({binary,profile:"player",output:join(root,"fixture")});
const id=id=>({by:"id",id});
const point=(x,y)=>({by:"point",x,y});
const call=async (op,args={})=>{
  const result=await app.send({op,...args});
  assert(result.ok,JSON.stringify(result));
  return result.result;
};
const delay=ms=>call("pause",{ms});
const wait=(name,absent=false)=>call("wait_for",{target:id(name),timeout_ms:5000,absent});
const find=async name=>(await call("inspect",{query:name,limit:150})).elements.find(e=>e.id===name);
const click=async name=>{
  await wait(name);
  for(let i=0;i<50;i++){
    const control=await find(name);
    if(control&&control.disabled!==true)return call("click",{target:id(name)});
    await delay(80);
  }
  assert.fail("Still disabled: "+name);
};
const state=()=>call("inspect",{query:"player-stage"});
const key=key=>call("press",{key});
const shots=[];
// Check the same row on both sides of the old seam. The launcher and menu
// buttons need independent feedback without interrupting the row's surface.
async function checkRowHover(selected) {
  const rows=(await call("inspect",{query:"library-row:"})).elements;
  const next=rows.find(e=>e.id?.startsWith("library-row:") && e.id!=="library-row:"+selected);
  assert(next,"A second game must be visible");
  const game=next.id.slice("library-row:".length);
  const ids=["choose-"+game,"library-play:"+game,"library-more:"+game];
  const [body,play,more]=await Promise.all(ids.map(find));
  assert([body,play,more].every(e=>e?.role==="Button"));
  const b=body.bounds, y=b.y+.27*b.height;
  const samples=[[b.x+.77*b.width,y],[play.bounds.x-4,y]];
  const colours=[];
  for (const target of ["library-guide",...ids]) {
    await call("move",{target:id(target)});
    await delay(120);
    const [left,right]=(await call("screenshot",{samples})).samples;
    assert.deepEqual(left,right,"Split hover background at "+target);
    colours.push(left);
  }
  assert.notDeepEqual(colours[0],colours[1],"Missing hover feedback");
  assert.deepEqual(colours[1],colours[2]);
  assert.deepEqual(colours[1],colours[3]);
  assert.equal((await state()).selected,selected);
}
// Returning from management should not leave the mouse focus ring behind.
// Tab wraps to the toolbar; reverse through menu and play to the final title.
async function checkTitleFocus(selected) {
  await click("choose-"+selected);
  await wait("back-instance");
  await click("back-instance");
  await wait("library-row:"+selected);
  await delay(420);
  const last=(await call("inspect",{limit:200})).elements.filter(e=>e.id?.startsWith("choose-")).at(-1);
  assert(last && last.role==="Button");
  const {x,y,width,height}=last.bounds;
  const samples=[[x+5,y+height/2],[x+width-3,y+height/2],
    [x+width*.65,y+2],[x+width*.65,y+height-2]];
  for (const k of ["tab","shift-tab","shift-tab"]) await key(k);
  const before=(await call("screenshot",{samples})).samples;
  await key("shift-tab");
  const focused=(await call("screenshot",{samples})).samples;
  assert.deepEqual((await find(last.id)).bounds,last.bounds,"Focus must not move the button");
  for (const [edge,colour] of focused.entries()) {
    assert(colour.some((channel,i)=>Math.abs(channel-before[edge][i])>18),
      "Missing title focus on "+["left","right","top","bottom"][edge]);
  }
  await key("enter");
  await wait("back-instance");
  await click("back-instance");
  await wait("library-row:"+selected);
  await delay(310);
  assert.equal((await state()).selected,selected);
}
const shot=async name=>{
  await delay(280);
  const data=await state();
  assert(!data.active && !data.pressed);
  const image=await call("screenshot");
  await copyFile(image.path,join(root,name+".png"));
  shots.push({name,page:data.page,viewport:data.viewport,selected:data.selected});
};
async function character(route, id){
  await wait(id);
  const {reduced}=await call("preview_inventory_motion",{enabled:true});
  const positions=[];
  for(const [name,x,y] of [["left",0.03,0.12],["right",0.97,0.68]]){
    await call("move",{target:point(x,y)});
    await delay(170);
    const pose=(await state()).portrait;
    assert(pose&&pose.width>0);
    assert.equal(pose.head,pose.body);
    assert(Math.abs(pose.nod+pose.pitch)<0.0001);
    positions.push(pose);
    await shot(route+"-"+name);
  }
  if(!reduced)assert.notEqual(positions[0].head,positions[1].head);
  assert.equal((await state()).portrait.renders,positions[1].renders);
  await call("preview_inventory_motion",{enabled:false});
  await click(id);
  await wait("my-skins");
  await shot(route+"-wardrobe");
  await key("escape");
  await wait("my-skins",true);
  await delay(340);
  await wait(id);
}
try {
  await call("resize",{width:1120,height:790});
  await wait("play");
  const original=(await state()).selected;
  await click("instance-library");
  await wait("library-guide");
  const row="library-row:"+original;
  await wait(row);
  await shot("library");
  await checkRowHover(original);
  await checkTitleFocus(original);
  await click("library-dedup");
  await wait("dedup-all");
  assert((await find("dedup-scan")).disabled);
  await click("dedup-all");
  await delay(250);
  assert(!(await find("dedup-scan")).disabled);
  await shot("dedup-selection");
  await click("dedup-close");
  await wait("dedup-close",true);
  await delay(290);
  await character("library","library-wardrobe");
  const large=(await find(row)).bounds.height;
  await click("library-compact");
  await delay(250);
  assert((await find(row)).bounds.height<large);
  await checkRowHover(original);
  await click("library-compact");
  await click("library-search");
  await call("type",{text:"no-such-profile"});
  await wait("library-clear-filters");
  await click("library-clear-filters");
  await wait(row);
  await call("move",{target:id("library-guide")});
  await state();
  await delay(650);
  await shot("guide-hover");
  await click("library-guide");
  await wait("guide-card-library-guide");
  await call("move",{target:point(0.82,0.85)});
  await shot("guide-pinned");
  await key("escape");
  await wait("guide-card-library-guide",true);
  await click("choose-"+original);
  await wait("back-instance");
  await shot("overview");
  await character("overview","game-wardrobe");
  assert.equal((await state()).selected,original);
  await click("世界");
  await wait("export-world");
  await wait("selected-world-icon");
  await shot("worlds");
  await click("world-row:Snowcap Copy");
  await wait("selected-world-icon",true);
  await wait("selected-world-art");
  await call("resize",{width:900,height:620});
  await shot("world-namesake");
  assert(!(await find("world-copy-name")) && !(await find("game-copy-name")));
  const visibleCopy=await find("copy-world");
  assert(visibleCopy&&visibleCopy.bounds.y+visibleCopy.bounds.height<=620,"copy should fit the compact window");
  await click("world-row:Snowcap");
  await wait("selected-world-icon");
  await shot("world-compact");
  await click("copy-world");
  await wait("world-busy",true);
  await click("world-copy-name");
  await call("type",{text:"Snowcap 备份"});
  await click("copy-as-game");
  await wait("game-copy-name");
  assert(!(await find("world-copy-name")));
  await shot("new-game-compact");
  await click("copy-into-game");
  await wait("world-copy-name");
  await call("resize",{width:1120,height:790});
  for (const [target,what] of [["preview-world-only","world-copy"],["preview-playable","playable-copy"]]){
    if(target==="preview-playable")await click("copy-as-game");
    await click(target);
    await wait("commit-world");
    await shot(what);
    await click("review-locations");
    await wait("review-paths");
    const paths=(await find("review-paths")).label;
    if(target==="preview-world-only"){
      assert(paths.includes("Snowcap 备份")&&paths.includes("saves"));
    }else{
      assert(paths.includes("新游戏位置")&&!paths.includes("Snowcap 备份"));
    }
    await click("review-locations");
    await wait("review-paths",true);
    await click("cancel-world");
    await wait("commit-world",true);
    await wait("back-to-worlds");
  }
  await click("back-to-worlds");
  await wait("export-world");
  await click("open-world-history");
  await wait("history-existing");
  assert(!(await find("history-secret")));
  await shot("history");
  // The manual picker is a native file dialog. Headless GPUI covers the
  // picker, and world-backup-replay covers unlock against a known location.
  await key("tab");
  await shot("history-tab");
  await key("shift-tab");
  await click("新建仓库…");
  await wait("history-repeat");
  await shot("create-history");
  await click("history-back");
  await wait("history-existing");
  await key("escape");
  await wait("history-existing",true);
  await delay(250);
  await click("open-world-history");
  await wait("history-existing");
  await shot("history-again");
  await click("外部来源");
  await wait("选择备份目录…");
  assert(!(await find("external-password")));
  await shot("external");
  await click("more-backup-tools");
  await wait("external-password");
  await shot("external-repositories");
  await key("escape");
  await wait("选择备份目录…",true);
  await delay(260);
  await click("导出");
  await shot("export");
  await wait("preset-1");
  await click("preset-1");
  await wait("review-files");
  await shot("presets");
  await click("review-files");
  await wait("edit-selection");
  await shot("personal-preview");
  await click("edit-selection");
  await wait("review-files");
  await click("Mod 管理");
  await wait("import-local-mod");
  await shot("local-mods");
  await click("设置");
  await wait("view-launch-defaults");
  await call("resize",{width:900,height:620});
  await shot("game-settings");
  await click("view-launch-defaults");
  await wait("运行条件");
  assert.equal((await state()).page,"settings");
  await shot("global-defaults");
  await click("nav-back");
  await wait("view-launch-defaults");
  assert.equal((await state()).selected,original);
  await shot("restored-settings");
  await click("back-instance");
  await wait(row);
  assert.equal((await state()).selected,original);
  await click("player");
  await wait("open-wardrobe");
  assert.equal((await state()).selected,original);
  await click("game-tools");
  await click("java");
  await wait("java-recommend-"+original);
  const recommendation=await find("java-recommend-"+original);
  assert.equal(recommendation.label,"下载 Java 21");
  await click(recommendation.id);
  // No intervening scroll or focus command: a click must reveal the requested version.
  await wait("java-selected-major");
  await delay(340);
  for(const key of ["java-catalog","java-selected-major","java-advanced"]){
    const element=await find(key);
    assert(element && element.bounds.y>=58 && element.bounds.y+element.bounds.height<=620,key);
  }
  assert.equal((await find("java-selected-major")).label,"Java 21");
  await click("nav-back");
  await wait("open-wardrobe");
  assert.equal((await state()).selected,original);
  await writeFile(join(root,"evidence.json"),JSON.stringify(shots,null,2));
  console.log("PASS game library, compact density, filtering, hover and pin, world copy reviews, history, export, mods, Java recommendation and return",shots.length);
}finally{await app.close()}
