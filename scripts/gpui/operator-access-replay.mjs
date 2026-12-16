// Test only the hidden operator workspace. The peer implements the subset
// of the MCSManager contract used by this journey. No external panel, real
// credential, creation request, agreement or system dialog is involved.
import assert from "node:assert/strict";
import http from "node:http";
import { copyFile, mkdir, writeFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { startReplay } from "./agent-client.mjs";

const [binary, root, ...extra] = process.argv.slice(2);
assert(binary && root && !extra.length && process.env.YLMCL_OPERATOR_QA_SUITE,
  "Supply an isolated signed QA suite, development binary and new output directory.");
const output = resolve(root);
await mkdir(output);
process.env.APPDATA = join(output,"appdata");
await mkdir(process.env.APPDATA);
delete process.env.YLMCL_CURSEFORGE_API_KEY;
process.env.YLMCL_REPLAY_OPERATOR="ready";
process.env.NO_PROXY="127.0.0.1,localhost";

const receipts=[], frames=[];
const name="林海驿站";
const peer=http.createServer((req,res)=>{
  const url=new URL(req.url,"http://127.0.0.1");
  req.resume();
  const path=url.pathname;
  const reply=(data,status=200)=>{
    res.writeHead(200,{"Content-Type":"application/json"});
    res.end(JSON.stringify({status,data}));
  };
  if(url.searchParams.get("apikey")!=="local-ui-witness" ||
     req.headers["x-requested-with"]!=="XMLHttpRequest")return reply(null,403);
  receipts.push([req.method,path]);
  if(path==="/desk/api/auth")return reply({instances:[
    {daemonId:"alpine",instanceUuid:"home",nickname:name},
    {daemonId:"other",instanceUuid:"second",nickname:"测试副本"},
  ]});
  if(url.searchParams.get("daemonId")!=="alpine"||url.searchParams.get("uuid")!=="home")
    return reply(null,403);
  if(path==="/desk/api/instance" && req.method==="GET")return reply({
    instanceUuid:"home",status:3,config:{nickname:name},info:{mcPingOnline:true,currentPlayers:3},
  });
  if(path==="/desk/api/files/" && req.method==="PUT")
    return reply("max-players=24\nlevel-name=Isles\nrcon.password=hidden-fixture-string\n");
  if(path==="/desk/api/protected_instance/outputlog")
    return reply("[Server thread/INFO] [Replay] Synthetic local panel output");
  if(path==="/desk/api/files/list")return reply({items:[{name:"world",type:0}],total:1});
  return reply(null,404);
});
await new Promise((ok,fail)=>peer.once("error",fail).listen(0,"127.0.0.1",ok));
const base="http://127.0.0.1:"+peer.address().port+"/desk/";
let app;
try{
  app=await startReplay({binary,profile:"operator",output:join(output,"trace")});
  const id=id=>({by:"id",id});
  const label=name=>({by:"label",name});
  const target=x=>typeof x==="string"?id(x):x;
  const send=async(op,args={})=>{
    const r=await app.send({op,...args});
    assert.equal(r.ok,true,JSON.stringify(r));
    return r.result;
  };
  const wait=(key,state)=>send("wait_for",{target:target(key),timeout_ms:5000,...(state?{state}:{})});
  const click=key=>send("click",{target:target(key)});
  const pause=ms=>send("pause",{ms});
  const inspect=async()=>{
    const s=await send("inspect",{limit:182});
    assert(!s.active&&!s.pressed,"Replay must not be in the foreground");
    return s;
  };
  const element=(all,key)=>{
    const e=all.elements.find(v=>v.id===key);
    assert(e,"Control not visible: "+key);
    return e;
  };
  async function enabled(key){
    for(let i=0;i<40;i++){
      const control=element(await inspect(),key);
      if(!control.disabled)return;
      await pause(75);
    }
    assert.fail("Still disabled: "+key);
  }
  async function shot(name){
    await pause(290);
    const {path,width,height}=await send("screenshot");
    await copyFile(path,join(output,name+".png"));
    const state=await inspect();
    frames.push({name,width,height,page:state.page});
  }
  const field=async(name,text)=>{
    await click(label(name));
    await send("type",{text});
  };
  await send("resize",{width:900,height:620});
  await wait("new-server");
  await pause(480);
  const coreBounds=async(min,width)=>{
    const hits=(await inspect()).elements.filter(e=>e.id==="command-core");
    assert.equal(hits.length,1,"exactly one command block");
    const b=hits[0].bounds;
    assert(b.width>=min&&b.width<=width&&b.y>=56,JSON.stringify(b));
  };
  await coreBounds(200,320);
  await shot("01-welcome");
  await send("resize",{width:1280,height:820});
  await shot("01-wide");
  await coreBounds(270,320);
  await send("resize",{width:900,height:620});
  await pause(270);
  await click("bring-server");
  await wait("browse-server");
  assert.equal(element(await inspect(),"inspect-server").disabled,true);
  await shot("02-inspect");
  await click("new-server");
  await wait("server-eula");
  assert.equal(element(await inspect(),"create-server-submit").disabled,true);
  assert.equal(element(await inspect(),"server-eula").checked,false);
  await shot("03-vanilla");
  await coreBounds(58,80);
  await click("paper-mode");
  await wait("server-eula");
  assert.equal(element(await inspect(),"server-eula").checked,false);
  await shot("04-paper");
  await click("pack-mode");
  await wait("search-server-packs");
  const row="modrinth-v2:feed-000";
  await wait(row);
  const before=await inspect();
  const search=element(before,"search-server-packs").bounds;
  const source=element(before,"server-pack-source:modrinth-v2").bounds;
  assert(search.y+search.height<=source.y,"Search button overlaps controls below");
  assert(search.x+search.width<=before.viewport.width && search.x>before.viewport.width*.75);
  await shot("05-packs");
  await click(row);
  await wait("back-to-packs");
  await shot("06-release");
  await click("back-to-packs");
  await wait(row);
  assert.equal(element(await inspect(),row).id,row);
  await click("back-to-server-library");
  await wait("library-tasks");
  await click("library-tasks");
  await wait("task-new");
  await shot("07-empty-tasks");
  await click("back-to-server-library");
  await wait("connect-remote");
  await click("connect-remote");
  await wait("panel-submit","disabled");
  await wait("panel-discover","disabled");
  await click("panel-allow-backup");
  const checked=await inspect();
  assert.equal(element(checked,"panel-allow-backup").checked,true);
  assert.equal(element(checked,"panel-allow-power").checked,false);
  await click("panel-manual");
  await wait(label("节点 ID（daemonId）"));
  const manual=await inspect();
  assert.equal(element(manual,"panel-allow-backup").checked,false,"Recheck grants for another target");
  assert.equal(element(manual,"panel-submit").disabled,true);
  await shot("08-manual");
  await click("panel-manual");
  await field("面板地址",base);
  await field("面板 API 密钥","local-ui-witness");
  await enabled("panel-discover");
  await click("panel-discover");
  await wait(label("绑定哪一台游戏服"));
  await click("panel-manual");
  await field("节点 ID（daemonId）","alpine");
  await field("游戏实例 ID（uuid）","home");
  await enabled("panel-submit");
  await shot("09-bind");
  await click("panel-submit");
  await wait("panel-refresh");
  await pause(620);
  const live=await inspect();
  assert(live.elements.some(e=>e.id==="overview" && e.label?.includes(name)));
  assert(!live.elements.some(e=>["start","stop","restart"].includes(e.id)),"Read-only binding exposed power actions");
  await shot("10-panel");
  await click("panel-logs");
  await wait("panel-copy-output");
  await shot("10b-output");
  await click("panel-properties");
  await wait("panel-toggle-raw-config");
  await shot("11-summary");
  await click("panel-recovery");
  await wait("panel-refresh-backups");
  await pause(420);
  assert(!(await inspect()).elements.some(e=>e.id==="panel-create-backup"));
  await shot("12-panel-backups");
  assert(receipts.some(([,p])=>p.endsWith("/auth")));
  assert(receipts.some(([,p])=>p.endsWith("/instance")));
  assert(receipts.some(([,p])=>p.endsWith("/files/")));
  assert(receipts.some(([,p])=>p.endsWith("/files/list")));
  assert(!receipts.some(([m])=>m==="POST"));
  await writeFile(join(output,"evidence.json"),JSON.stringify({frames,receipts},null,2));
  console.log("PASS signed intake and loopback panel," , frames.length,"frames,",receipts.length,"fixture requests, no POST");
}finally{
  try{await app?.close()}finally{peer.closeAllConnections();peer.close()}
}
