// Real GPUI controls and the signed local JVM witness. Timelines never
// capture frames. Screenshots are separate state/appearance checkpoints.
import {startReplay} from "./agent-client.mjs";
import assert from "node:assert/strict";
import {copyFile,mkdir,writeFile} from "node:fs/promises";
import {join,resolve} from "node:path";
const [binary,path,...rest]=process.argv.slice(2);
assert(binary && path && rest.length===0 && process.env.YLMCL_OPERATOR_QA_SUITE);
const root=resolve(path);
await mkdir(root);
process.env.APPDATA=join(root,"appdata");
await mkdir(process.env.APPDATA);
process.env.YLMCL_REPLAY_OPERATOR="local";
delete process.env.YLMCL_REPLAY_STATIC_ART;
delete process.env.YLMCL_CURSEFORGE_API_KEY;

const evidence=[];
const id=id=>({by:"id",id});
const point=(x,y)=>({by:"point",x,y});
async function run(fail){
  if(fail)process.env.YLMCL_CORE_FORCE_NATIVE_FAILURE="1";
  else delete process.env.YLMCL_CORE_FORCE_NATIVE_FAILURE;
  const app=await startReplay({binary,profile:"operator",output:join(root,fail?"fault":"live")});
  const call=async(op,args={})=>{
    const reply=await app.send({op,...args});
    assert(reply.ok,JSON.stringify(reply));
    return reply.result;
  };
  const pause=ms=>call("pause",{ms});
  const click=target=>call("click",{target:typeof target==="string"?id(target):target});
  const state=async()=>{
    const data=await call("inspect",{query:"operator-stage"});
    assert(!data.active&&!data.pressed);
    return data.operator;
  };
  const until=async (check,context)=>{
    for(let i=0;i<85;i++){
      const s=await state();
      if(check(s))return s;
      await pause(82);
    }
    throw Error(context+" "+JSON.stringify(await state()));
  };
  const take=async name=>{
    const {path}=await call("screenshot");
    await copyFile(path,join(root,name+".png"));
    const {core,state:server,tab}=await state();
    evidence.push({name,core,tab,server});
    return core;
  };
  const span=async(ms,start,end)=>{
    const at=(at_ms,event)=>({at_ms,event});
    const events=[];
    if(start){
      for(let j=0;j<=14;j++)events.push(at(Math.round(j*ms/21),{op:"move",
        target:point(...start.map((v,i)=>v+(end[i]-v)*j/14))}));
    }
    events.push(at(ms,{op:"paint",target:point(.52,.54)}));
    const timed=await call("timeline",{events,lateness_ms:70});
    assert(timed.passed,JSON.stringify(timed));
    return timed.max_lateness_ms;
  };
  try{
    await call("resize",{width:1220,height:820});
    const start=await until(s=>s?.active&&s.state==="stopped"&&s.details,"waiting for local fixture");
    assert.equal(start.core.running,false);
    assert(!start.core.scheduled && start.core.draws===null);
    await pause(480);
    if(!fail)await take("01-static");
    const {reduced}=await call("preview_core_motion",{enabled:true});
    if(reduced){
      await span(750);
      assert(!(await state()).core.scheduled);
      if(!fail)await take("reduced");
      return "reduced";
    }
    await until(s=>s.core.scheduled||s.core.failed,"loading lighting textures");
    if(fail){
      await take("fault-trigger");
      await until(s=>s.core.failed && !s.core.scheduled,"failure fallback");
      await pause(550);
      const fallback=await take("fault-still");
      assert(fallback.draws===null&&!fallback.loading);
      return "fallback";
    }
    const a=await take("02-idle");
    await span(1350);
    const b=await take("03-rest");
    assert.equal(b.lamps.length,19);
    assert(b.draws>a.draws&&!b.failed && !b.running);
    assert.notDeepEqual(a.lamps,b.lamps);
    await click("power");
    assert((await state()).core.impulse);
    const running=await until(s=>s.state==="running"&&s.core.running&&s.generation,"waiting for real Ready");
    await span(1650);
    const live=await take("04-running");
    assert(live.running&&!live.impulse);
    await click("command-core");
    await until(s=>s.core.detail?.scheduled&&!s.core.scheduled,"inspector");
    await span(900,[.44,.52],[.295,.33]);
    const left=await take("05-left");
    await span(960,[.295,.33],[.69,.68]);
    const right=await take("06-right");
    assert(left.detail.running&&right.detail.running);
    assert(right.detail.angle[0]-left.detail.angle[0]>12);
    assert(left.detail.angle[1]-right.detail.angle[1]>5);
    await click(point(.58,.53));
    await span(130);
    const flash=await take("07-feedback");
    assert(flash.detail.impulse);
    await span(1240);
    const calm=await take("08-decay");
    assert(!calm.detail.impulse && !calm.scheduled);
    await call("press",{key:"escape"});
    await until(s=>!s.core.detail&&s.core.scheduled,"return to overview");
    await click("terminal");
    await until(s=>s.core.icon&&s.tab==="Terminal","title glyph");
    await span(800);
    await take("09-tool");
    await click("operations");
    assert.equal((await state()).generation,running.generation);
    await click("power");
    await until(s=>s.state==="stopped"&&!s.core.running,"stop");
    await span(1700);
    await take("10-stopped");
    await call("preview_core_motion",{enabled:false});
    await pause(200);
    const frozen=await take("11-inactive");
    await span(800);
    const same=await state();
    assert(!same.core.scheduled&&!same.core.loading&&!same.core.failed);
    assert.deepEqual(same.core.lamps,frozen.lamps);
    assert.equal(same.core.draws,frozen.draws);
    await click("switch-player");
    const done=await until(s=>!s.active,"leave");
    assert(!done.core.scheduled && done.core.draws===null);
    return "complete";
  }finally{await app.close()}
}
const result=await run(false);
if(result==="complete")assert.equal(await run(true),"fallback");
await writeFile(join(root,"motion-evidence.json"),JSON.stringify({result,evidence},null,2));
console.log("Operator lighting:",result,evidence.length,"samples");
