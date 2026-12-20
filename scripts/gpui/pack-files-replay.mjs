// Two manifest-bound artifacts. All metadata is provided by the isolated fixture.
import assert from "node:assert/strict";
import { mkdir, writeFile, copyFile, readFile, readdir } from "node:fs/promises";
import { join, resolve } from "node:path";
import { startReplay } from "./agent-client.mjs";
const [binary, out] = process.argv.slice(2);
assert(binary && out);
const root = resolve(out);
await mkdir(root);
process.env.TEMP = process.env.TMP = process.env.APPDATA = root;
const pair = process.argv.includes("--pair");
process.env.YLMCL_REPLAY_LIBRARY = pair ? "pack-pair" : "pack-files";
delete process.env.YLMCL_CURSEFORGE_API_KEY;
const trace = join(root,"trace");
const files = join(trace,"drop-samples");
const app = await startReplay({binary,profile:"player",output:trace});
const call = async (op,fields={}) => {
  const r = await app.send({op,...fields});
  assert(r.ok,JSON.stringify(r).slice(-500));
  return r.result;
};
const id = id => ({by:"id",id});
const pause = ms => call("pause",{ms});
const click = name => call("click",{target:id(name)});
const wait = (name,absent=false) => call("wait_for",{target:id(name),absent,timeout_ms:5000});
const capture = async name => {
  await pause(400);
  await copyFile((await call("screenshot")).path,join(root,name+".png"));
};
try {
  await mkdir(files);
  await writeFile(join(files,".ylmcl-test-root"),"");
  await call("resize",{width:900,height:620});
  await wait("waiting-tasks");
  const awaitCount=async n=>{
    for(let i=0;i<50;i++){
      const chip=(await call("inspect",{limit:130})).elements.find(e=>e.id==="waiting-tasks");
      if(chip?.label.startsWith(n+" 项安装")) return;
      await pause(100);
    }
    assert.fail("wrong number of tasks awaiting files");
  };
  if(pair){
    await awaitCount(2);
    await click("waiting-tasks");
    await wait("task-guide");
    await capture("pair");
    const tasks=(await call("inspect",{limit:130})).elements.filter(e=>e.label?.includes("去补齐"));
    assert.equal(tasks.length,2);
    await click(tasks.find(e=>e.label.includes("远方灯塔")).id);
    await wait("取消任务");
    await click("取消任务");
    await wait("task-title",true);
    await awaitCount(1);
    await click("player");
    assert.equal((await call("inspect",{limit:1})).page,"home");
  }
  await capture("home");
  const chip=(await call("inspect",{limit:130})).elements.find(e=>e.id==="waiting-tasks");
  assert(chip.label.includes("1 项安装"));
  await click("waiting-tasks");
  await wait("choose-pack-files");
  const detail=async()=> (await call("inspect",{limit:130})).elements;
  assert((await detail()).some(e=>e.id==="task-title" && e.label.includes("山谷探险")));
  assert((await detail()).some(e=>e.id==="waiting-file-count" && e.label.includes("2 个文件")));
  assert(!(await detail()).some(e=>e.id==="task-current-stage"));
  await click("back-to-tasks");
  await wait("task-title",true);
  await capture("list");
  await call("resize",{width:980,height:740});
  await click("game-catalog");
  await click("center-jobs");
  await pause(500);
  const rows=(await call("inspect",{limit:100})).elements.filter(e=>e.label?.includes("查看任务：山谷探险"));
  assert.equal(rows.length,1);
  assert(rows[0].label.includes("去补齐"));
  await click(rows[0].id);
  await wait("choose-pack-files");
  await capture("waiting");
  for(const [file,content] of [["wrong.jar","villagE"],["renamed.jar","village"]]){
    await writeFile(join(files,file),content);
    const result=await call("file_drop",{action:"shell",names:[file]});
    assert.equal(result.shell_copy,true);
    await pause(600);
    await wait("choose-pack-files");
    await capture(file.split(".")[0]);
    assert.equal(await readFile(join(files,file),"utf8"),content);
    const remaining=file==="wrong.jar" ? 2 : 1;
    assert((await detail()).some(e=>e.id==="waiting-file-count" && e.label.includes(remaining+" 个文件")));
  }
  const profile=(await readdir(root)).find(n=>n.startsWith("ylmcl-ui-replay-"));
  await writeFile(join(root,profile,"Downloads","MapCompass-1.20.1.jar"),"compass");
  await wait("choose-pack-files",true);
  await wait("waiting-tasks",true);
  await capture("done");
  assert.equal((await call("inspect",{limit:1})).notifications,0);
  console.log("PASS two restricted files, reject same-size mismatch, renamed drop and Downloads auto-continue");
} catch(e) {
  await capture("error").catch(()=>{});
  throw e;
} finally {
  await app.close();
}
