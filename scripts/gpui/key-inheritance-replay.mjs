// Native GPUI, loopback installer and disposable configuration files only.
import assert from "node:assert/strict";
import { mkdir, writeFile, copyFile, readFile, readdir } from "node:fs/promises";
import { join, resolve } from "node:path";
import { startReplay } from "./agent-client.mjs";
import { zip } from "./sample-zip.mjs";

const [binary,out,mode]=process.argv.slice(2);
assert(binary&&out);
const root=resolve(out);
await mkdir(root);
process.env.TEMP=process.env.TMP=process.env.APPDATA=root;
delete process.env.YLMCL_CURSEFORGE_API_KEY;
process.env.YLMCL_REPLAY_LIBRARY="installed";
const app=await startReplay({binary,profile:"player",output:join(root,"trace")});
const call=async(op,fields={})=>{
  const r=await app.send({op,...fields});
  assert(r.ok,JSON.stringify(r).slice(-500));
  return r.result;
};
const pause=ms=>call("pause",{ms});
const id=id=>({by:"id",id});
const wait=(key,state="visible")=>call("wait_for",{target:id(key),state,timeout_ms:5000});
const click=async key=>{await wait(key);await call("click",{target:id(key)});};
const all=async()=> (await call("inspect",{limit:200})).elements;
const shot=async name=>{
  await pause(350);
  await copyFile((await call("screenshot")).path,join(root,name+".png"));
  console.log(name);
};
const state=()=>call("inspect",{query:"player-stage"});
const newFile=async (path,data)=>writeFile(path,data,{flag:"wx"});
try {
  await call("resize",mode==="compact"?{width:900,height:620}:{width:1180,height:820});
  await wait("play");
  if(mode==="light"){
    await click("window-preferences");
    await click("外观");
    await wait("effects-guide");
    await call("click",{target:{by:"label",name:"浅色"}});
    for(let i=0;i<45&&(await state()).effects.color!=="light";i++)await pause(80);
    assert.equal((await state()).effects.color,"light");
    await click("player");
    await wait("play");
  }
  const selected=(await state()).selected;
  const profiles=(await readdir(root)).filter(n=>n.startsWith("ylmcl-ui-replay-"));
  assert.equal(profiles.length,1);
  const dir=join(root,profiles[0],"instances");
  const games=(await readdir(dir)).filter(n=>/^i-[a-f0-9-]+$/.test(n));
  assert(games.includes(selected)&&games.length===3);
  const other=games.find(i=>i!==selected);
  const target=join(dir,selected,"game"),source=join(dir,other,"game");
  if(mode==="first"){
    await click("download-tasks");
    await pause(450);
    const tasks=(await all()).filter(e=>e.label?.startsWith("查看任务："));
    assert.equal(tasks.length,1);
    await click(tasks[0].id);
    await click("task-keys");
    await wait("keys-close");
    await pause(350);
    await call("click",{target:{by:"label",role:"ComboBox",name:"来源游戏"}});
    await click("option-"+other);
    await wait("keys-remember");
    await shot("first-run");
    await click("keys-remember");
    await pause(500);
    await shot("remembered");
    await click("keys-close");
    await pause(400);
    await assert.rejects(readFile(join(target,"options.txt")),{code:"ENOENT"});
  }
  const options="lang:zh_cn\r\nkey_key.jump:key.keyboard.space\r\nkey_key.inventory:key.keyboard.e\r\nfov:0.4\r\n";
  const copy="lang:en_us\nkey_key.jump:key.keyboard.j\nkey_key.inventory:key.keyboard.i\n";
  const configs=[
    ["litematica","Hotkeys",{openGuiMainMenu:"M",openGuiMaterialList:"M,L",toggleSchematicRendering:"M,G",easyPlaceUseKey:"BUTTON_2"},
      {openGuiMainMenu:"H",openGuiMaterialList:"LEFT_ALT,L",toggleSchematicRendering:"U",easyPlaceUseKey:"V"}],
    ["tweakeroo","TweakHotkeys",{tweakFreeCamera:"X",tweakFastRightClick:"B"},{tweakFreeCamera:"J",tweakFastRightClick:"F6"}],
    ["minihud","InfoHotkeys",{coordinates:"C"},{coordinates:"F8"}],
    ["itemscroller","Hotkeys",{moveItems:"A"},{moveItems:"LEFT_SHIFT,G"}],
    ["malilib","Generic",{openGuiConfigs:"A,C"},{openGuiConfigs:"LEFT_ALT,C"}],
  ];
  if(mode==="rules"){
    configs[0][2]={openGuiMainMenu:"M",openGuiMaterialList:"M,L",toggleSchematicRendering:"M,G",selectionNudgeModifier:"LEFT_ALT"};
    configs[0][3]={openGuiMainMenu:"H",openGuiMaterialList:"F9,F10",toggleSchematicRendering:"U",selectionNudgeModifier:""};
  }
  const originals=new Map();
  for(const game of [target,source]){
    await newFile(join(game,"options.txt"),game===target?options:copy);
    await mkdir(join(game,"mods"),{recursive:true});
    await mkdir(join(game,"config"),{recursive:true});
    for(const [mod,section,before,after] of configs){
      await newFile(join(game,"mods",mod+".jar"),zip({"fabric.mod.json":JSON.stringify({schemaVersion:1,id:mod,name:mod,version:"1"})}));
      const entries=Object.fromEntries(Object.entries(game===target?before:after).map(([k,keys])=>[k,{keys}]));
      if(mode==="rules"&&mod==="litematica"){
        const strict={activate_on:"PRESS",context:"INGAME",allow_extra_keys:false,order_sensitive:true};
        entries.openGuiMaterialList.settings={...strict,order_sensitive:false};
        entries.layerNext={keys:"F10,F9",settings:strict};
        entries.selectionNudgeModifier.settings={allow_empty:game===target};
      }
      const file=join(game,"config",mod+".json");
      const raw=JSON.stringify({[section]:entries,untouched:game===target?"target":"source"});
      await newFile(file,raw);
      originals.set(file,raw);
    }
  }
  const world=join(target,"saves","island");
  await mkdir(world,{recursive:true});
  await newFile(join(world,"level.dat"),"never change");
  await click("instance-library");
  await click("choose-"+selected);
  await wait("back-instance");
  await shot("01-game");
  await click("instance-keys");
  await wait("keys-close");
  await shot("02-from");
  if(mode!=="first"){
    await call("click",{target:{by:"label",role:"ComboBox",name:"来源游戏"}});
    await click("option-"+other);
  }
  await wait("keys-all");
  await shot("03-groups");
  await click("key-open-2");
  await shot("04-keys");
  if(mode==="partial"){
    await click("key-group-0");
    await click("key-group-2");
    await click("key-item-2");
    await shot("selection");
  }else{
    await click("keys-all");
  }
  await click("keys-review");
  await wait("keys-apply");
  await shot("05-review");
  if(mode==="rules"){
    const labels=(await all()).map(e=>e.label||"");
    assert(labels.some(l=>l.includes("selectionNudgeModifier")&&l.includes("无需按键")));
    assert(labels.some(l=>l.includes("openGuiMaterialList")&&l.includes("可能重叠")));
  }
  if(mode!=="partial")assert((await all()).some(e=>e.id==="keys-apply" && e.label.includes("已核对")));
  if(mode==="changed"){
    // Only replace the exact mock configuration that this script just wrote.
    const path=join(target,"options.txt");
    assert.equal(await readFile(path,"utf8"),options);
    const changed=options+"music:0.3\r\n";
    await writeFile(path,changed);
    await click("keys-apply");
    await wait("keys-refresh");
    await shot("stale");
    assert(!(await all()).some(e=>["keys-remember","keys-review"].includes(e.id)));
    assert.equal(await readFile(path,"utf8"),changed);
    for(const [file,bytes] of originals)assert.equal(await readFile(file,"utf8"),bytes);
    await writeFile(path,options);
    await click("keys-refresh");
    await click("keys-all");
    await click("keys-review");
  }
  await click("keys-apply");
  await wait("keys-result");
  await shot("06-done");
  assert.equal(await readFile(join(target,"options.txt"),"utf8"),mode==="partial"?options:options.replace("space","j").replace("keyboard.e","keyboard.i"));
  for(const [mod,section,original,values] of configs){
    const written=JSON.parse(await readFile(join(target,"config",mod+".json"),"utf8"));
    assert.equal(written.untouched,"target");
    if(mode==="rules"&&mod==="litematica"){
      assert.equal(written[section].selectionNudgeModifier.settings.allow_empty,true);
      assert.equal(written[section].openGuiMaterialList.settings.order_sensitive,false);
      assert.equal(written[section].layerNext.keys,"F10,F9");
    }
    for(const [k,v] of Object.entries(values)){
      const keep = mode==="partial" && (mod!=="litematica" || k==="easyPlaceUseKey");
      assert.equal(written[section][k].keys,keep?original[k]:v);
    }
  }
  await click("keys-close");
  await pause(450);
  await click("instance-keys");
  await wait("keys-undo");
  for(let i=0;i<45 && (await all()).find(e=>e.id==="keys-undo")?.disabled;i++)await pause(100);
  await click("keys-undo");
  await shot("07-undo");
  await click("keys-apply");
  await wait("keys-result");
  await shot("08-restored");
  assert.equal(await readFile(join(target,"options.txt"),"utf8"),options);
  assert.equal(await readFile(join(source,"options.txt"),"utf8"),copy);
  for(const [path,bytes] of originals)assert.equal(await readFile(path,"utf8"),bytes);
  assert.equal(await readFile(join(world,"level.dat"),"utf8"),"never change");
  assert.equal((await state()).selected,selected);
  console.log("PASS",mode==="partial"?"3 selected changes in 1 file":"11 changes across 6 files","restored original bytes, world and home choice unchanged");
} catch(e) {
  await shot("error").catch(()=>{});
  console.log((await all()).map(el=>el.id).slice(-35));
  throw e;
} finally { await app.close(); }
