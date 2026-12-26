// Real GPUI controls, a disposable local game and a real encrypted backup.
// No native dialogs, external account, OS clipboard or live game directory.
import assert from "node:assert/strict";
import {copyFile, mkdir, readFile, readdir, writeFile} from "node:fs/promises";
import {join, resolve} from "node:path";
import {gzipSync} from "node:zlib";
import {startReplay} from "./agent-client.mjs";
import {withTestWindow} from "../window-fixture.mjs";

const [binary, out, tone="dark"] = process.argv.slice(2);
assert(binary && out && ["dark","light"].includes(tone));
const output = resolve(out);
await mkdir(output);

// Small NBT compounds with real, different folder and world names.
function level(name,index) {
  const tag=(t,s)=>Buffer.concat([Buffer.from([t]),str(s)]);
  function str(s) {
    const b=Buffer.from(s), n=Buffer.alloc(2);
    n.writeUInt16BE(b.length);return Buffer.concat([n,b]);
  }
  const number=Buffer.alloc(4),last=Buffer.alloc(8);
  number.writeInt32BE(index%3?1:0);
  last.writeBigInt64BE(BigInt(Date.UTC(2026,11,22-index,10,38)));
  return gzipSync(Buffer.concat([
    tag(10,""),tag(10,"Data"),tag(8,"LevelName"),str(name),
    tag(3,"GameType"),number,tag(4,"LastPlayed"),last,
    tag(10,"Version"), tag(8,"Name"),str("1.21.1"), Buffer.from([0,0,0]),
  ]));
}
await withTestWindow(output,async work=>{
  const data=join(work,"data");
  await mkdir(data);
  process.env.APPDATA=process.env.TEMP=process.env.TMP=data;
  process.env.YLMCL_REPLAY_LIBRARY="worlds";
  delete process.env.YLMCL_REPLAY_OPERATOR;
  delete process.env.YLMCL_CURSEFORGE_API_KEY;
  const app=await startReplay({binary,profile:"player",output:join(data,"trace")});
  const call=async(op,fields={})=>{
    const r=await app.send({op,...fields});
    assert(r.ok,r.error);return r.result;
  };
  const id=id=>({by:"id",id});
  const controls=async()=>(await call("inspect",{limit:200})).elements;
  const find=async name=>(await controls()).find(e=>e.id===name);
  const delay=ms=>call("pause",{ms});
  const key=key=>call("press",{key});
  const wait=async(test,context)=>{
    const until=Date.now()+90000;
    while(Date.now()<until){
      const list=await controls();
      if(test(list))return;
      assert(!list.some(e=>e.id==="history-error"||e.id==="world-error"),"Action failed while waiting for "+context);
      await delay(400);
    }
    assert.fail("Timed out waiting for "+context);
  };
  const ready=name=>wait(list=>list.some(e=>e.id===name&&!e.disabled),name);
  const click=async name=>{await ready(name);await call("click",{target:id(name)})};
  const type=async(name,text)=>{await click(name);await call("type",{text})};
  const idle=()=>wait(list=>!list.some(e=>e.id==="history-busy"||e.id==="world-busy"),"completion");
  const shots=[];
  const shot=async name=>{
    await delay(440);
    const f=await call("screenshot");
    await copyFile(f.path,join(output,name+".png"));
    shots.push(name); console.log(name);
  };
  const dismiss=async()=>{await key("escape");await delay(380)};
  const passphrase="offline fixture worlds 273";
  try {
    await call("resize",{width:1220,height:820});await ready("play");
    if(tone==="light"){
      await click("window-preferences");await click("外观");await ready("effects-guide");
      await call("click",{target:{by:"label",name:"浅色"}});
      await delay(420);await click("player");await ready("play")
    }
    const current=(await call("inspect",{query:"player-stage"})).selected;
    assert(/^i-[\w-]+$/.test(current));
    const folders=(await readdir(data)).filter(n=>n.startsWith("ylmcl-ui-replay-"));
    assert.equal(folders.length,1);
    const base=join(data,folders[0]); await readFile(join(base,".ylmcl-test-root"));
    const game=join(base,"instances",current,"game");
    const saves=join(game,"saves");
    const rows=[
      ["溪谷小镇","Riverbend"],["旷野列车","Railway"],["云上建筑练习","天际线"],
      ["溪谷小镇","Riverbend-old"],["林地探险","Woodland"],["珊瑚岛","Coral"],
      ["不会发生世界串档的很长很长的名字 · Plateau","Plateau"],["风车山丘","Windmill"]
    ];
    const initial=level(rows[0][0],0);
    for(const [i,[name,folder]] of rows.entries()){
      const dest=join(saves,folder);await mkdir(dest,{recursive:true});
      await writeFile(join(dest,"level.dat"),level(name,i),{flag:"wx"});
      await writeFile(join(dest,"proof.txt"),"original-"+i,{flag:"wx"});
    }
    await writeFile(join(game,"options.txt"),"test preference",{flag:"wx"});
    await mkdir(join(game,"journeymap"));
    await writeFile(join(game,"journeymap","map-test"),"untouched",{flag:"wx"});
    await click("instance-library");
    await click("library-history");await ready("history-existing");await shot("00-library");
    assert((await find("go-to-game-saves")).disabled,"No default game chosen for backup");
    await key("tab");await shot("00-tab");await key("shift-tab");await shot("00-shift");
    await key("tab");await key("enter");await ready("选择备份目录…");
    await shot("00-external");await click("自主历史库");
    await call("click",{target:{by:"label",name:"要备份哪份游戏里的世界",role:"ComboBox"}});
    await ready("option-"+current);await shot("00-choose");
    await click("option-"+current);await click("go-to-game-saves");
    await ready("backup-world");await shot("01-saves");
    await type("filter-worlds","Riverbend-old");await ready("world-row:Riverbend-old");
    assert(!await find("backup-world"),"Hidden world must not be actionable");
    await click("world-row:Riverbend-old");await shot("02-filtered");
    await click("filter-worlds");await key("ctrl-a");await key("backspace");await delay(300);
    await click("world-row:Riverbend");
    await click("copy-world");await ready("preview-world-only");await click("copy-as-game");
    await click("world-extras");await shot("03-options");
    await click("back-to-worlds");
    await click("backup-world");await ready("新建仓库…");await shot("04-start");
    await click("新建仓库…");await ready("history-repeat");await shot("05-create");
    await type("history-secret",passphrase);await type("history-repeat",passphrase);
    await click("history-confirm");await ready("history-note");
    await type("history-note","更新模组之前");await shot("06-confirm");
    await click("history-confirm");await ready("恢复为新世界");await shot("07-saved");
    await dismiss();
    const from=join(saves,"Riverbend");
    await writeFile(join(from,"proof.txt"),"newer progress");
    await type("filter-worlds","Riverbend");await delay(270);
    await click("open-world-history");await ready("known-history-0");await shot("08-known");
    await click("known-history-0");await ready("history-secret");await shot("09-unlock");
    await click("history-secret");await key("enter");await delay(230);
    assert(await find("history-secret"),"Editing a password must not close the dialog");
    await click("skip-archive");
    await type("history-secret",passphrase);await click("打开已有仓库…");await ready("恢复为新世界");
    await click("history-tools");await click("history-management");await ready("cycle-three");await shot("09-library");
    await click("toggle-history-sources");await ready("cycle-generic");await shot("09-sources");
    await click("cycle-three");await delay(250);
    assert(!await find("cycle-apply"),"Manual save must never be removable by rotation");
    await click("cycle-back");await click("cycle-only");await ready("cycle-apply");await shot("09-unused");
    await click("cycle-back");await click("cycle-back");await click("history-tools");
    await click("history-details");await click("沿用所选历史");await type("history-note","加了新模组");await shot("10-continue");
    await click("history-confirm");await ready("恢复为新世界");
    const points=(await controls()).filter(e=>e.id?.startsWith("world-point-"));
    assert.equal(points.length,2);
    const earlier=points.find(v=>v.label.includes("更新模组之前"));assert(earlier);
    await click("history-filter");await type("history-search","更新模组之前");await delay(300);
    assert.equal((await controls()).filter(e=>e.id?.startsWith("world-point-")).length,1);
    assert(!await find("恢复为新世界"),"Hidden backup must not be actionable");
    await click(earlier.id);await ready("恢复为新世界");
    await click("history-search");await key("ctrl-a");await key("backspace");await click("history-filter");
    await shot("11-timeline");
    await click("恢复为新世界");await ready("restore-preview");await shot("12-restore");
    await click("history-restore-copy");await ready("history-confirm");await shot("13-game-copy");
    await click("history-restore-world");await ready("history-confirm");
    await type("history-name","../错误目录");await delay(200);
    assert((await find("history-confirm")).disabled && !(await find("restore-preview")));
    await shot("13-invalid");
    await click("history-name");await key("ctrl-a");await key("backspace");
    await type("history-name","溪谷旧进度");await delay(180);
    assert((await find("restore-preview")).label.includes("溪谷旧进度"),"Must show latest destination before resize");
    await call("resize",{width:900,height:620});await shot("14-small-restore");
    assert((await find("restore-preview")).label.includes("溪谷旧进度"));
    await click("history-confirm");await ready("history-locate");await shot("15-return");
    const restored=join(saves,"溪谷旧进度");
    assert.deepEqual(await readFile(join(restored,"level.dat")),initial);
    assert.equal(await readFile(join(restored,"proof.txt"),"utf8"),"original-0");
    assert.equal(await readFile(join(from,"proof.txt"),"utf8"),"newer progress");
    assert.equal(await readFile(join(saves,"Riverbend-old","proof.txt"),"utf8"),"original-3");
    await dismiss();await idle();await ready("world-selected");await shot("16-new-save");
    assert((await find("world-selected")).label.includes("溪谷旧进度"));
    assert(await find("backup-world"),"The restored world must be visible despite the prior filter");
    assert.equal((await call("inspect",{query:"player-stage"})).selected,current);
    assert.equal(await readFile(join(game,"options.txt"),"utf8"),"test preference");
    assert.equal(await readFile(join(game,"journeymap","map-test"),"utf8"),"untouched");
    console.log("PASS same-name, backup, close, unlock, continuation, recovery, original/sidecar bytes and selection",shots.length);
  }catch(e){
    console.error("stage",shots.at(-1),(await controls()).map(v=>v.id).filter(Boolean).slice(-33));
    await shot("failed-check");throw e;
  }finally{await app.close()}
});
