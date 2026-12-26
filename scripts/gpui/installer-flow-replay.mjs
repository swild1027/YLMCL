// Opt-in hidden native launcher and fixed loopback installer only. The test
// compiles one tiny local Java witness. It never executes a pack's code.
import assert from "node:assert/strict";
import {copyFile, mkdir, readFile, readdir, stat, writeFile} from "node:fs/promises";
import {join, resolve} from "node:path";
import {zip} from "./sample-zip.mjs";
import {startReplay} from "./agent-client.mjs";
import {withTestWindow} from "../window-fixture.mjs";

const [binary, dir, mode = "check"] = process.argv.slice(2);
assert(binary && dir && process.env.YLMCL_COMPAT_JDK && ["check","baseline","timing","pause","cancel"].includes(mode));
const out = resolve(dir);
await mkdir(out);
await withTestWindow(out, async work => {
  const temp=join(work,"temp");
  await mkdir(temp);
  process.env.APPDATA=process.env.TEMP=process.env.TMP=temp;
  process.env.YLMCL_REPLAY_LIBRARY="forge-flow";
  for (const key of ["_JAVA_OPTIONS","JDK_JAVA_OPTIONS","JAVA_TOOL_OPTIONS","YLMCL_CURSEFORGE_API_KEY","YLMCL_REPLAY_OPERATOR"]) delete process.env[key];
  const trace=join(work,"trace");
  const win=await startReplay({binary,profile:"player",output:trace});
  async function call(op, fields={}){
    const ret=await win.send({op,...fields});
    assert(ret.ok,ret.error??op);
    return ret.result;
  }
  const controls=async()=> (await call("inspect",{limit:160})).elements;
  const click=id=>call("click",{target:{by:"id",id}});
  const pause=ms=>call("pause",{ms});
  const captured=new Set();
  async function capture(name){
    if(captured.has(name))return;
    captured.add(name);
    const shot=await call("screenshot");
    await copyFile(shot.path,join(out,name+".png"));
  }
  try {
    const locations=(await readdir(temp)).filter(n=>n.startsWith("ylmcl-ui-replay-"));
    assert.equal(locations.length,1);
    const data=join(temp,locations[0]);await readFile(join(data,".ylmcl-test-root"));
    const files=join(trace,"drop-samples");
    await mkdir(files);
    await writeFile(join(files,".ylmcl-test-root"),"");
    const name="云海群山.mrpack";
    const manifest={formatVersion:1,game:"minecraft",versionId:"1",name:"云海群山",dependencies:{minecraft:"1.20.1",forge:"47.4.20"},files:[]};
    const entries={"modrinth.index.json":JSON.stringify(manifest)};
    for(let n=0;n<320;n++)entries["overrides/config/scene-"+n+".txt"]="item-"+n;
    await writeFile(join(files,name),zip(entries),{flag:"wx"});
    await call("resize",{width:1190,height:815});
    await pause(450);
    await call("file_drop",{action:"shell",names:[name]});
    await call("wait_for",{target:{by:"id",id:"pack-install"},timeout_ms:5000});
    await pause(260);
    await click("pack-install");
    await call("wait_for",{target:{by:"id",id:"back-to-tasks"},timeout_ms:5000});
    if(mode==="pause" || mode==="cancel"){
      await call("wait_for",{target:{by:"id",id:"stage-meter-installer_client"},timeout_ms:5000});
      await click("暂停");
      await call("wait_for",{target:{by:"id",id:"继续"},timeout_ms:5000});
      await pause(1750);
      const held=await controls();
      assert(held.some(el=>el.id==="继续") && !held.some(el=>el.id==="stage-meter-installing_loader"));
      await capture("00-paused");
      if(mode==="cancel"){
        await click("取消任务");
        await call("wait_for",{target:{by:"id",id:"取消任务"},absent:true,timeout_ms:5000});
        const names=async(f)=>readdir(join(data,f),{recursive:true}).catch(e=>{if(e.code==="ENOENT")return [];throw e});
        for(let i=0;i<35 && (await names("acquisition/tasks")).some(n=>n.endsWith(".json"));i++)await pause(180);
        const tasks=(await names("acquisition/tasks")).filter(n=>n.endsWith(".json"));
        const candidates=(await names("instances")).filter(n=>n.endsWith("instance.json"));
        const payloads=(await names("cache")).filter(n=>/\.(blob|part|resume|partial)$/.test(n));
        assert.deepEqual({tasks,candidates,payloads},{tasks:[],candidates:[],payloads:[]});
        assert.deepEqual(await readFile(join(files,name)),zip(entries));
        await capture("00-cancelled");
        console.log("PASS cancel during preparation removed private files, task and fresh unshared cache and preserved original ZIP");
        return;
      }
      await click("继续");
    }
    const limit=Date.now()+45000;
    let done=false;
    const labels=new Set();
    while(Date.now()<limit){
      let el=await controls();
      if(el.some(x=>x.id==="manage-completed")){done=true;break}
      if(el.some(x=>x.id==="retry-task"))break;
      if(mode==="check" || mode==="pause"){
        for(const c of el.filter(x=>x.id?.startsWith("stage-meter-")))labels.add(c.id);
        if(el.some(x=>x.id==="stage-meter-prefetch_assets") && el.some(x=>["stage-meter-installer_inputs","stage-meter-installer_client"].includes(x.id))){
          await capture("01-parallel");
        }
        if(el.some(x=>x.id==="stage-meter-installing_loader"&&/[1-5] \/ 6/.test(x.label))){
          assert(!el.some(x=>x.id==="暂停"),"A running processor cannot pause");
          await capture("02-processors");
        }
        if(el.some(x=>x.id==="stage-meter-library"))await capture("03-staging");
      }
      await pause(captured.has("01-parallel")||mode!=="check"?240:110);
    }
    const tasks=join(data,"acquisition","tasks");
    const [file]=(await readdir(tasks)).filter(p=>p.endsWith(".json"));
    assert(file,"missing task receipt");
    const {facts:f}=JSON.parse(await readFile(join(tasks,file)));
    assert(done && f.state==="succeeded",JSON.stringify({done,state:f.state,phase:f.phase,error:f.error?.message?.slice(0,350)}));
    await pause(350);
    await capture("04-complete");
    const game=join(data,"instances",f.instance_id,"game");
    const steps=(await readdir(join(game,".ylmcl","logs"),{recursive:true})).filter(n=>/installer-\d\.log$/.test(n)).sort();
    assert.equal(steps.length,6);
    const finish=await Promise.all(steps.map(async(n,i)=>{
      const file=join(game,".ylmcl","logs",n);
      assert((await readFile(file,"utf8")).includes("local test processor "+i));
      return Math.round((await stat(file)).mtimeMs-f.created_unix_ms);
    }));
    const expected=JSON.parse(await readFile(join(data,"installer-witness","expected.json")));
    const buckets={};
    for(const [path,digest] of Object.entries(expected)){
      const role=path.startsWith("/runtime/")?"libraries":path.startsWith("/tool/")?"tools":path==="/client"?"client":/^\/[a-f0-9]{2}\//.test(path)?"objects":null;
      if(!role)continue;
      const offset=Math.round((await stat(join(data,"cache",digest+".blob"))).mtimeMs-f.created_unix_ms);
      (buckets[role]??=[]).push(offset);
    }
    const groups=Object.fromEntries(Object.entries(buckets).map(([role,values])=>[role,{first:Math.min(...values),last:Math.max(...values),count:values.length,beforeLastStep:values.filter(t=>t<finish.at(-1)).length}]));
    const evidence={elapsedMs:f.updated_unix_ms-f.created_unix_ms,networkBytes:f.network_bytes,
      processorEndMs:finish,groups,progress:f.execution.progress,stages:f.stages,fileGroups:f.execution.activity.file_groups,shots:[...captured]};
    console.log(JSON.stringify({ms:evidence.elapsedMs,groups,steps:finish}));
    await writeFile(join(out,"measurements.json"),JSON.stringify(evidence,null,2),{flag:"wx"});
    assert.equal(groups.tools.count,36);
    assert.equal(groups.libraries.count,77);
    assert.equal(groups.objects.count,256);
    if(mode==="pause")assert(captured.has("02-processors"));
    if(mode!=="baseline"){
      const inputs=f.stages.find(s=>s.id==="installer_inputs");
      assert(inputs?.completed===36 && inputs?.total===36);
      if(mode!=="pause")assert(groups.tools.first < groups.client.first && groups.client.first < groups.tools.last + 1300,
        "Client should overlap the tool downloads");
      assert(groups.libraries.beforeLastStep>0 && groups.objects.beforeLastStep>0);
      for(const group of evidence.fileGroups)assert.equal(group.completed,group.total,group.role);
      assert(!f.stages.some(s=>s.state==="waiting"||s.state==="active"));
      if(mode==="check"){
        for(const id of ["prefetch_libraries","prefetch_assets","installer_client","installing_loader"]){
          assert(labels.has("stage-meter-"+id),"No stage matched "+id);
        }
        assert(captured.has("01-parallel")&&captured.has("02-processors"));
      }
    }
    console.log("PASS",mode,"Forge staged, no game launched");
  }catch(e){
    console.error((await controls()).filter(v=>v.id).map(v=>v.id).slice(-34));
    await capture("failure");
    throw e;
  }finally{await win.close()}
});
