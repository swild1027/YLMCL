// Exercise real home controls, the loopback installer and the retained portrait.
// No installed fixture contains a game class. Do not press Play on these records.
import { startReplay } from "./agent-client.mjs";
import assert from "node:assert/strict";
import { mkdir, writeFile, copyFile } from "node:fs/promises";
import { join, resolve } from "node:path";

const [binary, output] = process.argv.slice(2);
assert(binary && output, "Pass the ui-replay exe and a new output directory");
const root = resolve(output);
await mkdir(root);
process.env.APPDATA = join(root, "appdata");
await mkdir(process.env.APPDATA);
delete process.env.YLMCL_CURSEFORGE_API_KEY;
const evidence = [];
const id = id => ({ by: "id", id });
const label = name => ({ by: "label", name, role: "Button" });
const point = (x,y) => ({ by: "point", x,y });

async function exercise(kind,work) {
  process.env.YLMCL_REPLAY_LIBRARY = kind;
  const win = await startReplay({binary, profile:"player", output:join(root,kind)});
  const send = async (op, args={}) => {
    const result = await win.send({op,...args});
    assert.equal(result.ok, true, JSON.stringify(result));
    return result.result;
  };
  const wait = (target, absent=false) => send("wait_for",{target,absent,timeout_ms:5000});
  const ready = async () => {
    for (let i=0; i<80; i++) {
      if ((await state()).busy === false) return;
      await pause(50);
    }
    assert.fail("Player actions still busy");
  };
  const click = async target => {
    await ready();
    return send("click",{target});
  };
  const pause = ms => send("pause",{ms});
  const state = async () => {
    const data=await send("inspect",{query:"player-stage"});
    assert(!data.active && !data.pressed);
    return data;
  };
  const size = async (width,height) => {
    const viewport=await send("resize",{width,height});
    assert.equal(viewport.width,width);
    assert.equal(viewport.height,height);
    await pause(230);
  };
  const sceneReady = async () => {
    for (let i=0;i<65;i++) {
      if ((await state()).sky_ready===true) return;
      await pause(70);
    }
    assert.fail("The normal landscape decode did not replace its preview");
  };
  const capture = async name => {
    const {path,width,height}=await send("screenshot");
    await copyFile(path,join(root,name+".png"));
    evidence.push({kind,name,width,height,...await state()});
  };
  try {
    await wait(id("home-hero-art"));
    await work({send,wait,click,pause,size,state,capture,ready,sceneReady});
  } finally { await win.close(); }
}

await exercise("empty", async ({size,wait,click,state,capture,sceneReady})=>{
  await size(900,620);
  await wait(id("first-download"));
  await wait(id("play"),true);
  assert.equal((await state()).selected,null);
  await capture("opening");
  await sceneReady();
  await capture("first-visit");
  await click(id("first-download"));
  await wait(id("latest:1.21.1"));
  await capture("first-catalog");
  await click(id("nav-back"));
  await wait(id("first-download"));
});

await exercise("installed", async ({send,wait,click,pause,state,size,capture,ready,sceneReady})=>{
  await size(1280,820);
  await wait(label("启动游戏"));
  const first=(await state()).selected;
  assert(first);
  await capture("opening-installed");
  await sceneReady();
  await capture("play");
  const {reduced}=await send("preview_inventory_motion",{enabled:true});
  for (const [w,h] of [[1280,820],[900,620]]) {
    await size(w,h);
    const poses=[];
    for(const [name,x,y] of [["left",0.12,0.16],["right",0.993,0.75]]) {
      await send("move",{target:point(x,y)});
      await pause(80);
      const {portrait}=await state();
      assert(portrait);
      assert.equal(portrait.head,portrait.body);
      assert(Math.abs(portrait.nod+portrait.pitch)<0.0001);
      poses.push(portrait);
      await capture("inventory-"+w+"-"+name);
    }
    if (!reduced) {
      assert(poses[0].body<0 && poses[1].body>0);
      assert(poses[0].pitch>0 && poses[1].pitch<0);
    } else assert(poses.every(p=>p.body===0 && p.pitch===0));
    await pause(550);
    assert.equal((await state()).portrait.renders,poses[1].renders,"a stationary pose was rasterized again");
  }
  await send("preview_inventory_motion",{enabled:false});
  await size(1280,820);
  await click(id("toggle-shelf-filter"));
  await pause(90);
  await send("type",{text:"日落"});
  await wait(label("云杉溪谷"),true);
  await send("press",{key:"escape"});
  await wait(label("云杉溪谷"));
  assert.equal((await state()).selected,first);
  await click(id("game-tools"));
  await wait(id("diagnostics"));
  await capture("tools");
  await click(id("diagnostics"));
  await pause(450);
  assert.equal((await state()).page,"diagnostics");
  assert.equal((await state()).portrait,null);
  await click(id("nav-back"));
  await wait(label("启动游戏"));
  assert.equal((await state()).selected,first);
  await click(id("card-manage"));
  await wait(id("back-instance"));
  await pause(350);
  await capture("manage");
  await click(id("back-instance"));
  await wait(label("启动游戏"));
  await click(label("日落群岛"));
  await wait(label("安装游戏"));
  const second=(await state()).selected;
  assert(second && second!==first);
  await capture("needs-install");
  await click(label("云杉溪谷"));
  await wait(label("启动游戏"));
  assert.equal((await state()).selected,first);
  await click(id("instance-library"));
  const target=id("library-play:"+second);
  await wait(target);
  await click(target);
  await wait(id("launch-completed-game"));
  await wait(id("manage-completed"));
  await pause(650);
  assert.equal((await state()).page,"transfers");
  await capture("second-installed");
  await click(id("player"));
  await wait(label("启动游戏"));
  assert.equal((await state()).selected,first,"installing B changed the home game");
  await click(label("日落群岛"));
  await ready();
  await wait(label("启动游戏"));
  assert.equal((await state()).selected,second);
  await capture("second-ready");
});

await exercise("twins",async ({size,click,wait,send,capture,state,ready})=>{
  await size(900,620);
  await wait(label("启动游戏"));
  const first=(await state()).selected;
  const {elements}=await send("inspect");
  const games=elements.filter(e=>e.id?.startsWith("choose-"));
  const second=games.find(e=>e.label.includes("同名") && e.id!=="choose-"+first);
  assert(second);
  await capture("two-copies");
  const baseline=(await state()).shelf_reads;
  await click(id(second.id));
  await wait(label("安装游戏"));
  assert.equal("choose-"+(await state()).selected,second.id);
  const long=games.find(e=>e.label.includes("山巅驿站"));
  assert(long);
  await click(id(long.id));
  await ready();
  assert.equal("choose-"+(await state()).selected,long.id);
  const play=(await send("inspect")).elements.find(e=>e.id==="play");
  assert(play && play.bounds.width>145 && play.bounds.y+play.bounds.height<=620);
  await capture("long-name");
  const normal=(await state()).shelf_reads;
  assert.deepEqual(normal,{library:baseline.library,identity:baseline.identity+2});
  // Dispatch without waiting for the login read after each card. Changing
  // selection must not reconcile the entire registry or revive a stale row.
  const sequence=[second.id,long.id,"choose-"+first];
  const events=[];
  for(let i=0;i<24;i++){
    const at=i*9;
    const target=id(sequence[i%3]);
    events.push({at_ms:at,event:{op:"move",target}},{at_ms:at+1,event:{op:"down"}},{at_ms:at+2,event:{op:"up"}});
  }
  const result=await send("timeline",{events,lateness_ms:100});
  assert.equal(result.expectations_pass,true);
  await ready();
  const latest=await state();
  assert.equal(latest.selected,first);
  assert.equal(latest.shelf_reads.library,baseline.library);
  assert(latest.shelf_reads.identity>normal.identity);
  await capture("latest-choice");
});
await writeFile(join(root,"evidence.json"),JSON.stringify(evidence,null,2));
console.log("PASS first visit, installed game, two sizes/poses, tools, manage, A → install B → A, namesakes, long title",evidence.length);
