// Both servers are made here by the signed, local replay fixture. Every
// promotion run verifies the live draft count and both files at session exit.
import assert from "node:assert/strict";
import {mkdir,copyFile,writeFile} from "node:fs/promises";
import {join,resolve} from "node:path";
import {startReplay} from "./agent-client.mjs";

const [binary,path,...extra]=process.argv.slice(2);
assert(binary&&path&&!extra.length);
for (const key of ["YLMCL_OPERATOR_QA_ROOT","YLMCL_OPERATOR_QA_SUITE","YLMCL_COMPAT_JDK"]) assert(process.env[key],key);
const output=resolve(path);
await mkdir(output);
process.env.APPDATA=join(output,"appdata");
await mkdir(process.env.APPDATA);
delete process.env.YLMCL_CURSEFORGE_API_KEY;
const proof=[];
async function run(mode){
  process.env.YLMCL_REPLAY_OPERATOR=mode;
  const app=await startReplay({binary,profile:"operator",output:join(output,mode)});
  const id=id=>({by:"id",id});
  async function send(op,args={}){
    const r=await app.send({op,...args});
    assert(r.ok,JSON.stringify(r));
    return r.result;
  }
  const click=key=>send("click",{target:id(key)});
  const wait=(key,absent=false)=>send("wait_for",{target:id(key),timeout_ms:5000,absent});
  const pause=ms=>send("pause",{ms});
  const controls=async()=>(await send("inspect",{limit:185})).elements;
  const el=async key=>(await controls()).find(e=>e.id===key);
  const status=async()=>{
    const s=await send("inspect",{query:"operator-stage"});
    assert(!s.active && !s.pressed && s.operator.installed);
    return s.operator;
  };
  async function ready(tab,trial){
    for(let n=0;n<70;n++){
      const v=await status();
      if(v.tab===tab && v.trial===trial && v.details && !v.reading && !v.writing && v.state==="stopped")return v;
      await pause(120);
    }
    assert.fail("Wrong owner, route or state: "+JSON.stringify(await status()));
  }
  async function settle(){
    await pause(230);
    await send("move",{target:{by:"point",x:0.62,y:0.09}});
    await pause(290);
  }
  async function capture(name, keyboard = false){
    // Moving the pointer for a clean hover-free screenshot would dismiss
    // the focus-visible indicator that the keyboard checks must capture.
    if (keyboard) await pause(400);
    else await settle();
    const current=await status();
    const file=await send("screenshot");
    await copyFile(file.path,join(output,name+".png"));
    proof.push({name,tab:current.tab,trial:current.trial,state:current.state,width:file.width,height:file.height});
  }
  async function scroll(y){
    await send("move",{target:{by:"point",x:0.54,y:0.76}});
    await send("scroll",{dx:0,dy:y});
    await pause(280);
  }
  try{
    const compact=mode!=="review-copy";
    await send("resize",compact?{width:900,height:620}:{width:1270,height:820});
    await wait("power");
    const initial=await ready("Overview",mode!=="local");
    if(mode==="local"){
      assert.equal(initial.count,1);
      await click("backup-space");
      await wait("full-backups");
      await click("full-backups");
      await wait("create-backup");
      await settle();
      assert(!(await el("create-backup")).disabled);
      await click("server-external-history");await wait("查找当前环境");
      await capture("00-operator-backups");
      // The first tab receives focus. Enter must activate it, not dismiss
      // this dialog. Deeper controls and Escape still use their own handlers.
      await send("press",{key:"enter"});await wait("history-existing");
      await send("press",{key:"tab"});await capture("00-tab",true);
      await send("press",{key:"shift-tab"});await capture("00-prev",true);
      await send("press",{key:"escape"});await wait("自主历史库",true);
      await settle();assert.equal((await status()).selected,initial.selected);
      await click("create-backup");
      await wait("restore-scoped");
      await capture("01-full");
      await click("restore-scoped");
      await wait("restore-config");
      await settle();
      assert.equal((await el("apply-rollback")).disabled,true);
      await click("restore-world");
      await wait("rollback-scope-counts");
      await capture("01-map-empty");
      assert((await el("rollback-scope-counts")).label.includes("本次不会恢复地图"));
      assert((await el("apply-rollback")).disabled);
      await click("restore-config");
      await wait("rollback-scope-counts");
      await capture("02-restore-scope");
      assert((await el("rollback-scope-counts")).label.includes("本次不会恢复地图"));
      assert.equal((await el("apply-rollback")).label,"仅恢复配置与模组 1 处");
      assert((await el("restore-world")).checked && (await el("restore-config")).checked);
      assert((await el("apply-rollback")).bounds.y+32<=620);
      await click("cancel-rollback");
      await wait("cancel-rollback",true);
      await settle();
      await click("show-trials");
      await wait("create-trial");
      await scroll(-238);
      await click("trial-port");
      await send("type",{text:"70000"});
      await click("create-trial");
      await capture("03-port");
      assert(!(await controls()).some(e=>e.id?.startsWith("open-trial-")));
      assert.equal((await status()).count,1);
      await click("trial-port");
      await send("press",{key:"ctrl-a"});
      await send("press",{key:"backspace"});
      await click("create-trial");
      let open;
      for(let n=0;n<55&&!open;n++){
        open=(await controls()).find(e=>e.id?.startsWith("open-trial-"));
        if(!open)await pause(120);
      }
      assert(open?.id,"new copy is not accessible from the selected backup");
      await capture("04-created");
      await click(open.id);
      const copy=await ready("Overview",true);
      assert.equal(copy.count,2);
      assert.notEqual(initial.selected,copy.selected);
      assert.equal(copy.core.running,false);
      assert.equal((await el("power")).disabled,true);
      assert((await el("trial-source")).label.includes("云杉港"));
      assert(!(await el("overview")).label.includes("试恢复-"));
      await capture("05-trial");
      await click("external-review");
      await pause(220);
      assert(!(await el("power")).disabled);
      await click("external-review");
      assert((await el("power")).disabled);
      return;
    }
    await click("config-space");
    await wait("maintenance-plan");
    await click("maintenance-plan");
    await ready("Changes",true);
    await wait("trial-promotion-path");
    const enter=async text=>{
      await click("trial-promotion-path");
      await send("press",{key:"ctrl-a"});
      await send("type",{text});
      await click("review-trial-promotion");
    };
    if(mode==="review-copy"){
      await enter("server.properties");
      await capture("06-refused");
      assert(!(await el("confirm-trial-promotion")));
    }
    await enter("plugins/Trial/config.yml");
    await wait("confirm-trial-promotion");
    await capture(mode==="review-copy"?"07-review-wide":"08-review");
    if(mode==="review-copy"){
      await click("cancel-trial-promotion");
      await wait("confirm-trial-promotion",true);
      assert.equal((await status()).selected,initial.selected);
      assert(!(await el("goto-promoted-server")));
      return;
    }
    await click("confirm-trial-promotion");
    await wait("confirm-trial-promotion",true);
    await wait("goto-promoted-server");
    await capture("09-receipt");
    assert.equal((await status()).selected,initial.selected);
    await click("goto-promoted-server");
    const original=await ready("Changes",false);
    assert.notEqual(original.selected,initial.selected);
    await wait("discard-0");
    assert(!(await el("discard-1")));
    await capture("10-live-draft");
    await click("preview-maintenance");
    await wait("cancel-plan-preview");
    await capture("11-review-live");
    assert.equal((await el("confirm-plan")).label,"应用并启动正式服");
    assert((await el("confirm-plan")).bounds.y+32<=620);
    await click("cancel-plan-preview");
    await wait("confirm-plan",true);
    await settle();
    assert.equal((await ready("Changes",false)).selected,original.selected);
    assert(await el("discard-0"));
  } finally {
    await app.close();
  }
}
for (const m of ["local","review-copy","stage-copy"])await run(m);
await writeFile(join(output,"checks.json"),JSON.stringify({proof,afterCancellation:0,afterStaging:1,liveFilesChanged:false,applied:false},null,2));
console.log("PASS backup, selective restore preview, trial, source and server binding, cancellation, staging and maintenance preview ("+proof.length+" frames)");
