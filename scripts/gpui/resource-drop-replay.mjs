// Exercises the real Shell drop target with inert JARs, ZIPs and two fixture worlds.
import assert from "node:assert/strict";
import { mkdir, readdir, readFile, writeFile, unlink, rmdir } from "node:fs/promises";
import { join } from "node:path";
import { playerReplay } from "./player-replay.mjs";
import { zip } from "./sample-zip.mjs";

const { app, root, wait, player, shot, call, controls } = await playerReplay("resource-drop");
const files = join(root, "trace", "drop-samples");
const pause = ms => call("pause", {ms});
async function click(id) {
  await wait(id);
  let prior;
  for(let n=0;n<16;n++) {
    const target=(await controls()).find(c=>c.id===id);
    if(target && !target.disabled) {
      const bounds=JSON.stringify(target.bounds);
      if(n>=2 && prior===bounds) return call("click",{target:{by:"id",id}});
      prior=bounds;
    }
    await pause(85);
  }
  throw Error("Control did not settle: "+id);
}
const text = data => Buffer.from(JSON.stringify(data));
const pack = (format, data = false) => zip({
  "pack.mcmeta": text({pack:{pack_format:format,description:"test"}}),
  [data ? "data/example/functions/demo.mcfunction" : "assets/example/lang/zh_cn.json"]: data ? "# example" : "{}",
});
const mod = version => zip({"fabric.mod.json":text({id:"demo",schemaVersion:1,name:"测试模组",version,depends:{minecraft:">=1.20 <1.21"}})});
const sources = new Map(Object.entries({
  ".ylmcl-test-root":Buffer.alloc(0),
  "旧版材质.zip":pack(15), "竹林.zip":pack(34), "风景.zip":pack(34),
  "柔光 1.22.zip":zip({"shaders/composite.fsh":"void main(){}"}),
  "存档任务.zip":pack(48,true),
  "双用途.zip":zip({"pack.mcmeta":text({pack:{pack_format:34}}),"assets/x/test":"{}","data/x/test":"{}"}),
  "错误的版本名-1.21.1.jar":mod("1.0.0"),
  "林地.jar":zip({"fabric.mod.json":text({id:"trees",version:"1.0",schemaVersion:1,depends:{minecraft:"1.20.x",fabricloader:">=0.15"}})}),
  "新加载器.jar":zip({"fabric.mod.json":text({id:"newer",version:"1.0",schemaVersion:1,depends:{minecraft:"1.20.x",fabricloader:">=0.19"}})}),
  "暖色.mrpack":zip({"modrinth.index.json":text({formatVersion:1,game:"minecraft",versionId:"demo",name:"暖色",dependencies:{minecraft:"1.21.1"},files:[]})}),
  "本地套件.zip":zip({"release.sig":"invalid","release.json":"{}","ylmcl-server-suite.exe":""}),
}));
const owned=[];
const status=async()=>(await call("inspect",{query:"intake",limit:1})).intake;
async function idle(){
  for(let n=0;n<75;n++){
    if(!(await status()).pending) return;
    await pause(65);
  }
  throw Error("Drop did not settle");
}
let shell=0;
async function drop(...names){
  await pause(300);
  if(names.length===1){
    const r=await call("file_drop",{action:"shell",names});
    assert.equal(r.shell_copy,true);
    shell++;
  }else{
    await call("file_drop",{action:"enter",names});
    await call("file_drop",{action:"submit"});
  }
  await pause(120);
  await idle();
}
const absent=path=>assert.rejects(readFile(path),{code:"ENOENT"});
const same=async(path,name)=>assert.deepEqual(await readFile(path),sources.get(name));
const choices=async()=> (await controls()).filter(c=>c.id?.startsWith("drop-game-"));
try{
  await mkdir(files);
  for (const [name,bytes] of sources){await writeFile(join(files,name),bytes,{flag:"wx"});owned.push(join(files,name));}
  const profile=(await readdir(root)).find(n=>n.startsWith("ylmcl-ui-replay-"));
  const instances=join(root,profile,"instances");
  const id=(await player()).selected;
  const game=join(instances,id,"game");
  const old="旧版材质.zip";
  await drop(old);
  await wait("drop-game-0");
  await shot("01-select-game");
  const list=await choices();
  assert.equal(list.length,3);
  assert(list[0].label.includes("日落群岛"),JSON.stringify(list));
  assert(list[0].label.endsWith("版本匹配"));
  assert(list.slice(1).every(c=>c.label.endsWith("不匹配")));
  await click("drop-game-0");
  await pause(470);
  await idle();
  await absent(join(game,"resourcepacks",old));
  const matched=[];
  for(const other of await readdir(instances)){
    if(!other.startsWith("i-")||other===id)continue;
    const output=join(instances,other,"game","resourcepacks",old);
    try { await same(output,old);matched.push(other); }
    catch(e){ if(e.code!=="ENOENT")throw e; }
  }
  assert.equal(matched.length,1);
  assert.equal((await player()).selected,id);
  await shot("02-outside-done");
  const jar="错误的版本名-1.21.1.jar";
  await drop(jar);
  await wait("drop-game-0");
  const mods=await choices();
  assert.match(mods[0].label,/日落群岛.*Fabric.*版本匹配$/);
  await shot("02-pick-fabric");
  await click("drop-game-0");
  await pause(470);
  await idle();
  await same(join(instances,matched[0],"game","mods",jar),jar);
  await absent(join(game,"mods",jar));
  assert.equal((await player()).selected,id);
  await click("instance-library");
  await click("choose-"+matched[0]);
  await wait("back-instance");
  await drop("林地.jar");
  assert(!(await status()).dialog);
  await same(join(instances,matched[0],"game","mods","林地.jar"),"林地.jar");
  await drop("新加载器.jar");
  await wait("drop-resource-warning");
  assert((await controls()).some(c=>c.id==="drop-resource-warning" && c.label.includes("0.16.10") && c.label.includes("0.19")));
  await shot("02-loader");
  await absent(join(instances,matched[0],"game","mods","新加载器.jar"));
  await click("drop-cancel-resource");
  await shot("02-direct-mod");
  await click("back-instance");
  await click("choose-"+id);
  await wait("back-instance");
  await drop("竹林.zip");
  assert.equal((await choices()).length,0);
  await same(join(game,"resourcepacks","竹林.zip"),"竹林.zip");
  await shot("03-direct");
  await drop("竹林.zip","风景.zip");
  await wait("drop-resource-error");
  const partial=await controls();
  assert(partial.some(c=>c.id==="drop-resource-error" && c.label.includes("竹林.zip")));
  assert(partial.some(c=>c.id==="drop-resource-saved" && c.label.includes("风景.zip") && !c.label.includes("竹林.zip")));
  await same(join(game,"resourcepacks","竹林.zip"),"竹林.zip");
  await same(join(game,"resourcepacks","风景.zip"),"风景.zip");
  await shot("04-partial");
  await click("drop-failure-close");
  await drop(old);
  await wait("drop-resource-warning");
  await shot("05-version");
  await click("drop-cancel-resource");
  await absent(join(game,"resourcepacks",old));
  await drop(old);
  await click("drop-install-anyway");
  await pause(450);
  await idle();
  await same(join(game,"resourcepacks",old),old);
  const shader="柔光 1.22.zip";
  await drop(shader);
  await same(join(game,"shaderpacks",shader),shader);
  await shot("06-shader");
  await drop("存档任务.zip");
  await wait("drop-world-1");
  await shot("07-save");
  await click("drop-world-1");
  await pause(500);
  await idle();
  await same(join(game,"saves","Snowcap Copy","datapacks","存档任务.zip"),"存档任务.zip");
  await absent(join(game,"saves","Snowcap","datapacks","存档任务.zip"));
  await absent(join(game,"resourcepacks","存档任务.zip"));
  await drop("双用途.zip");
  await wait("drop-use-assets");
  await shot("08-both");
  await click("drop-use-assets");
  await pause(460);
  await idle();
  await same(join(game,"resourcepacks","双用途.zip"),"双用途.zip");
  await click("Mod 管理");
  await wait("import-local-mod");
  await drop(jar);
  await wait("drop-resource-warning");
  await shot("09-mod");
  assert((await controls()).some(c=>c.id==="drop-resource-warning" && c.label.includes("Fabric")));
  await writeFile(join(files,jar),mod("2.0.0"));
  await click("drop-install-anyway");
  await wait("drop-resource-error");
  await absent(join(game,"mods",jar));
  await click("drop-failure-close");
  await writeFile(join(files,jar),sources.get(jar));
  await drop(jar);
  await click("drop-install-anyway");
  await wait("select-visible-mods");
  await same(join(game,"mods",jar),jar);
  await shot("10-mod-done");
  await drop("暖色.mrpack");
  await wait("pack-recognized");
  await drop("本地套件.zip");
  await wait("drop-resume-global");
  assert((await controls()).some(c=>c.id==="pack-file-name" && c.label==="暖色.mrpack"));
  await click("pack-cancel");
  await pause(350);
  await shot("11-deferred");
  await click("drop-resume-global");
  await pause(450);
  assert((await status()).sheet);
  assert(!(await controls()).some(c=>c.id==="suite-drop-commit"));
  await shot("11-suite");
  await call("press",{key:"escape"});
  await pause(350);
  await drop(jar);
  await wait("drop-cancel-resource");
  await drop("暖色.mrpack");
  await wait("drop-resume-global");
  await click("drop-cancel-resource");
  await pause(350);
  await click("drop-resume-global");
  await wait("pack-recognized");
  await click("pack-cancel");
  assert.equal((await player()).selected,id);
  for (const [name,bytes] of sources) assert.deepEqual(await readFile(join(files,name)),bytes);
  console.log("PASS",JSON.stringify({shell,rankedTarget:matched[0],original:id}));
}catch(error){
  const ui=await shot("error").catch(()=>[]);
  console.error(ui.filter(x=>x.id?.match(/drop|suite|mod|world/)).slice(0,15).map(c=>[c.id,c.label]));
  throw error;
}finally{
  await app.close();
  for(const path of owned)await unlink(path);
  await rmdir(files);
}
