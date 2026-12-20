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
process.env.YLMCL_REPLAY_LIBRARY = "pack-files";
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
  await call("resize",{width:980,height:740});
  await click("game-catalog");
  await click("center-jobs");
  await pause(500);
  const rows=(await call("inspect",{limit:100})).elements.filter(e=>e.label?.includes("查看任务：山谷探险"));
  assert.equal(rows.length,1);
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
  }
  const profile=(await readdir(root)).find(n=>n.startsWith("ylmcl-ui-replay-"));
  await writeFile(join(root,profile,"Downloads","MapCompass-1.20.1.jar"),"compass");
  await wait("choose-pack-files",true);
  await capture("done");
  console.log("PASS two restricted files, reject same-size mismatch, renamed drop and Downloads auto-continue");
} catch(e) {
  await capture("error").catch(()=>{});
  throw e;
} finally {
  await app.close();
}
