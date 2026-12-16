// The only search accepted here is the disposable folder supplied by the
// recovery fixture. Never confirm a host drive or start a game in a replay.
import assert from "node:assert/strict";
import {copyFile,mkdir,writeFile} from "node:fs/promises";
import {join,resolve} from "node:path";
import {startReplay} from "./agent-client.mjs";
const [binary,destination,...extra]=process.argv.slice(2);
assert(binary && destination && !extra.length);
const output=resolve(destination);
await mkdir(output);
process.env.APPDATA=join(output,"appdata");
await mkdir(process.env.APPDATA);
process.env.YLMCL_REPLAY_LIBRARY="recovery";
delete process.env.YLMCL_CURSEFORGE_API_KEY;
const app=await startReplay({binary,profile:"player",output:join(output,"trace")});
const evidence=[];
try {
  async function send(op,args={}){
    const result=await app.send({op,...args});
    assert(result.ok,JSON.stringify(result));
    return result.result;
  }
  const id=id=>({by:"id",id});
  const click=key=>send("click",{target:id(key)});
  const wait=(key,absent=false)=>send("wait_for",{target:id(key),absent,timeout_ms:5000});
  const pause=ms=>send("pause",{ms});
  const state=async()=>{
    const r=await send("inspect",{query:"player-stage"});
    assert(!r.active && !r.pressed);
    return r;
  };
  const controls=async()=>(await send("inspect",{limit:180})).elements;
  const element=async key=>(await controls()).find(e=>e.id===key);
  const row=async (prefix,part)=>(await controls()).find(e=>e.id?.startsWith(prefix) && e.id.includes(part));
  const settle=async()=>{
    await pause(240);
    await send("move",{target:{by:"point",x:0.56,y:0.137}});
    await pause(260);
  };
  async function capture(name){
    await settle();
    const {path,width,height}=await send("screenshot");
    await copyFile(path,join(output,name+".png"));
    evidence.push({name,width,height});
  }
  await send("resize",{width:900,height:620});
  await wait("first-library");
  await click("first-library");
  await wait("scan-folder");
  await capture("01-find");
  assert(!(await element("library-search")),"There must be only one search target");
  await click("scan-fixed-disks");
  await wait("dismiss-deep-version-scan");
  await capture("02-disks");
  const disks=(await controls()).filter(e=>e.id?.startsWith("library-drive-"));
  if (disks.length){
    await click("library-drives-all");
    await pause(130);
    assert.equal((await element("confirm-deep-version-scan")).disabled,true);
    await click(disks[0].id);
    await pause(130);
    assert(!(await element("confirm-deep-version-scan")).disabled);
    const chosen=(await controls()).filter(e=>e.id?.startsWith("library-drive-")&&e.checked);
    assert.equal(chosen.length,1);
    await capture("03-chosen");
  }
  await click("dismiss-deep-version-scan");
  await wait("dismiss-deep-version-scan",true);
  await settle();
  assert(!(await element("library-scan-status")));
  await click("scan-folder");
  await wait("result-local");
  await capture("04-discovered");
  assert.equal((await element("result-all")).label,"全部 6");
  assert.equal((await element("result-local")).label,"原地添加 3");
  assert.equal((await element("result-other")).label,"其他资料 2");
  assert.equal((await state()).selected,null);
  assert.equal((await element("result-copy")).label,"导入副本 1");
  await click("scan-coverage");
  await capture("04-coverage");
  await click("scan-coverage");
  await click("result-other");
  await capture("05-other");
  assert(!(await row("accept-library-candidate:","")));
  const other=await row("explain-game:","绿野");
  assert(other);
  await click(other.id);
  await wait("import-found-pack");
  await capture("06-explain");
  await click("dismiss-found-game");
  await wait("dismiss-found-game",true);
  await settle();
  await click("result-local");
  await capture("07-native");
  const actions=(await controls()).filter(e=>e.id?.startsWith("accept-library-candidate:"));
  assert.equal(actions.length,3);
  assert.equal(new Set(actions.map(e=>Math.round(e.bounds.x))).size,1);
  const backup=await row("accept-library-candidate:","海岛工坊");
  assert(backup);
  await click(backup.id);
  await wait("confirm-found-game");
  await capture("07-backup");
  await click("dismiss-found-game");
  await wait("dismiss-found-game",true);
  await settle();
  assert.equal((await state()).selected,null);
  await click("game-result-search");
  await send("type",{text:"白桦"});
  await capture("08-filter");
  const hit=await row("accept-library-candidate:","白桦林");
  assert(hit);
  assert(!(await row("accept-library-candidate:","夜航")));
  assert.equal((await state()).selected,null);
  await click(hit.id);
  await wait("library-directory-notice");
  await capture("09-connected");
  assert((await element("library-directory-notice")).label.includes("白桦林"));
  const selected=(await state()).selected;
  assert(selected);
  await send("resize",{width:1270,height:810});
  await click("library-scan-tools");
  await wait("game-result-search");
  await capture("10-empty-filter");
  await click("result-all");
  await click("game-result-search");
  await send("press",{key:"ctrl-a"});
  await send("press",{key:"backspace"});
  await capture("11-remaining");
  assert.equal((await element("result-all")).label,"全部 5");
  assert.equal((await element("result-local")).label,"原地添加 2");
  assert(!(await row("accept-library-candidate:","白桦林")));
  assert.equal((await state()).selected,selected);
  await writeFile(join(output,"checks.json"),JSON.stringify({disks:disks.length,confirmedDisks:0,locations:6,accepted:1,frames:evidence},null,2));
  console.log("PASS folder discovery, scope cancellation, filters, guidance, one explicit registration, "+evidence.length+" frames");
} finally {
  await app.close();
}
