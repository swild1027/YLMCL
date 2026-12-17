// Local-only release rehearsal. Both private keys live only in this Node process.
import assert from 'node:assert/strict';
import {startReplay} from '../gpui/agent-client.mjs';
import { createHash, generateKeyPairSync, sign } from 'node:crypto';
import { createServer } from 'node:http';
import { execFileSync, execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { tmpdir } from 'node:os';
import { resolve, join, dirname } from 'node:path';
import fs from 'node:fs';
const root = fs.mkdtempSync(join(tmpdir(), 'ylmcl-rehearsal-'));
const out = resolve(process.env.CARGO_TARGET_DIR || 'target', 'debug');
const release = generateKeyPairSync('ed25519'), suite = generateKeyPairSync('ed25519');
const pub = pair => Buffer.from(pair.publicKey.export({format:'jwk'}).x,'base64url').toString('hex');
const sha = b => createHash('sha256').update(b).digest('hex');
const files = new Map(), hits = [];
const server = createServer((req,res) => {
  const b = files.get(req.url.slice(1));
  hits.push(req.url);
  if (!b) return res.writeHead(404).end();
  res.writeHead(200, {'Content-Length':b.length,'Content-Type':'application/octet-stream'}).end(b);
});
await new Promise(r=>server.listen(0,'127.0.0.1',r));
const env = {...process.env, YLMCL_RELEASE_PUBLIC_KEY:pub(release), YLMCL_SUITE_PUBLIC_KEY:pub(suite),
  YLMCL_QA_RELEASE_PORT:String(server.address().port)};
env.YLMCL_LAUNCHER_MIN_SUITE='0.0.0';
const cargo = (...args)=>execFileSync('cargo',['build','--locked',...args],{env,stdio:'inherit'});
function zip(entries){
  const dir=fs.mkdtempSync(join(root,'bundle-'));
  for(const [name,bytes] of Object.entries(entries)) fs.writeFileSync(join(dir,name),bytes);
  execFileSync('pwsh',['-NoProfile','-Command',
    '[IO.Compression.ZipFile]::CreateFromDirectory($env:QA_DIR,($env:QA_DIR+".zip"),[IO.Compression.CompressionLevel]::Fastest,$false)'],
    {env:{...process.env,QA_DIR:dir}});
  return fs.readFileSync(dir+'.zip');
}
const exe='ylmcl-gpui.exe', supervisor='ylmcl-session-supervisor.exe', manager='ylmcl-server-suite.exe';
const profile = name => {
  const dir=join(root,name);
  fs.mkdirSync(dir);
  fs.writeFileSync(join(dir,'qa-only'),'unchanged');
  return dir;
};
const run = async (action,dir,ok=true) => {
  try {
    await promisify(execFile)(join(out,exe),['--qa-release',action,dir],{windowsHide:true,timeout:90000});
  } catch(e){
    if(ok || e.killed || !e.code) throw e;
    return e.stderr;
  }
  assert.ok(ok,action+' should fail');
};
const current = data=>fs.readFileSync(join(data,'server-suite/program/current'),'utf8');
const receipt = (data,name)=>join(data,'native-desktop/releases',name);
try{
  console.log('QA output',root);
  cargo('-p','ylmcl-server-suite','-p','ylmcl-session');
  cargo('--manifest-path','desktop-gpui/Cargo.toml','--features','ui-replay','--bin','ylmcl-gpui');
  const bytes=name=>fs.readFileSync(join(out,name));
  const version=fs.readFileSync('desktop-gpui/Cargo.toml','utf8').match(/^version = "([^"]+)"/m)[1];
  const pair=zip({[exe]:bytes(exe),[supervisor]:bytes(supervisor)});
  const asset=(name,version,bytes)=>{
    files.set(name,bytes);
    return {version,size:bytes.length,sha256:sha(bytes),url:'https://github.com/swild1027/YLMCL/releases/download/qa/'+name};
  };
  const launcher=asset('launcher.zip',version,pair);
  const index='ylmcl-release.json';
  function publish(n,broken=false,minimum=n>=3?version:'0.1.0',legacy=false) {
    const versionSuite='0.1.'+n;
    const parts={[manager]:bytes(manager),...(legacy ? {'console.js':'','index.html':'QA','console.css':''} : {})};
    const inner=Buffer.from(JSON.stringify({id:'ylmcl.server-suite',protocol:1,platform:'windows-x64',version:versionSuite,
      ...(legacy ? {} : {min_launcher:minimum}),
      files:Object.fromEntries(Object.entries(parts).map(([name,b])=>[name,{size:b.length,sha256:sha(b)}]))}));
    const jar=zip({...parts,'release.json':inner,'release.sig':sign(null,inner,broken?release.privateKey:suite.privateKey)});
    const payload=JSON.stringify({schema:1,product:'1.0.'+n,platform:'windows-x64',protocol:1,notes:'QA '+n,
      expires:Math.floor(Date.now()/1000)+3600,launcher,suite:asset('suite.zip',versionSuite,jar),
      launcher_sha256:sha(bytes(exe)),supervisor_sha256:sha(bytes(supervisor)),
      min_launcher:minimum,min_suite:env.YLMCL_LAUNCHER_MIN_SUITE});
    const signature=sign(null,Buffer.from(payload),release.privateKey);
    if(n===1){
      const spec=JSON.parse(payload);
      for(const name of ['launcher','suite']){
        spec[name].file=name+'.zip';
        fs.writeFileSync(join(root,spec[name].file),files.get(spec[name].file));
      }
      const input=join(root,'spec.json'),request=join(root,'request.json'),seal=join(root,index),sig=join(root,'signature.bin');
      fs.writeFileSync(input,JSON.stringify(spec));
      const issue=(...args)=>execFileSync(process.execPath,['scripts/release/manifest.mjs',...args],{env,stdio:'inherit'});
      issue('prepare',input,request);
      assert.equal(fs.readFileSync(request,'utf8'),payload);
      fs.writeFileSync(sig,signature);
      issue('seal',input,seal,sig);
      files.set(index,fs.readFileSync(seal));
    }else files.set(index,Buffer.from(JSON.stringify({payload,signature:signature.toString('hex')})));
  }
  if(process.argv.includes('--recovery-only')){
    publish(1);
    const data=profile('rescue');
    await run('launcher',data);
    const pending=receipt(data,'pending.json'), active=receipt(data,'active.json');
    const original=fs.readFileSync(pending);
    await run('recover-entry',data);
    assert.deepEqual(fs.readFileSync(pending),original);
    assert.ok(!fs.existsSync(active));
    fs.writeFileSync(join(data,'slow-start'),'yes');
    await run('boot',data);
    assert.equal(fs.readFileSync(join(data,'ready'),'utf8'),version);
    assert.ok(!fs.existsSync(pending));
    const proof=fs.readFileSync(active);
    fs.unlinkSync(join(data,'recovered'));
    fs.writeFileSync(join(data,'fail-before-ready'),'yes');
    await run('boot',data);
    for(let n=0;n<100 && !fs.existsSync(join(data,'attempted'));++n) await new Promise(r=>setTimeout(r,100));
    assert.ok(fs.existsSync(join(data,'attempted')));
    await run('recover-entry',data);
    assert.equal(fs.readFileSync(join(data,'recovered'),'utf8'),'original');
    assert.deepEqual(fs.readFileSync(active),proof);
    assert.equal(fs.readFileSync(join(data,'qa-only'),'utf8'),'unchanged');
    console.log('PASS pending preserved, slow candidate ready, activated startup failure, original entry rescue');
    const delayed=profile('delayed');
    await run('launcher',delayed);
    fs.writeFileSync(join(delayed,'delay-ready'),'yes');
    try {
      // execFile waits for inherited output streams. Observe the parent
      // exit itself so a live child cannot keep the test waiting for EOF.
      const {spawn}=await import('node:child_process');
      const proc=spawn(join(out,exe),['--qa-release','boot',delayed],{windowsHide:true,stdio:'ignore'});
      await new Promise((ok,fail)=>{proc.once('error',fail);proc.once('exit',code=>code===0?ok():fail(Error('parent failed')))});
      assert.ok(fs.existsSync(join(delayed,'leasing')));
      assert.ok(fs.existsSync(receipt(delayed,'pending.json')));
      assert.ok(!fs.existsSync(receipt(delayed,'active.json')));
      assert.match(JSON.parse(fs.readFileSync(receipt(delayed,'status.json'))),/尚未确认/);
      await run('recover-entry',delayed,false);
    } finally {
      fs.unlinkSync(join(delayed,'delay-ready'));
    }
    for(let n=0;n<200 && !fs.existsSync(join(delayed,'ready'));++n) await new Promise(r=>setTimeout(r,100));
    assert.equal(fs.readFileSync(join(delayed,'ready'),'utf8'),version);
    assert.ok(!fs.existsSync(receipt(delayed,'pending.json')));
    console.log('PASS candidate survived timeout, rescue refused while busy, later ready accepted');
  }else if(process.argv.includes('--floor-only')){
    const data=profile('direct');
    publish(1);
    const first=files.get(index);
    const test=async(binary,action,expected)=>{
      try{
        await promisify(execFile)(binary,['--qa-release',action,data],{windowsHide:true,timeout:30000});
      }catch(e){
        if(!expected) throw e;
        assert.match(e.stderr,expected);
        return;
      }
      assert.ok(!expected,'expected suite management to be blocked');
    };
    const local=join(data,'local.zip');
    fs.writeFileSync(local,files.get('suite.zip'));
    await run('local',data);
    await test(join(out,exe),'manage');
    console.log('PASS zero floor, real manager hello');
    env.YLMCL_LAUNCHER_MIN_SUITE='0.1.2';
    cargo('--manifest-path','desktop-gpui/Cargo.toml','--features','ui-replay','--bin','ylmcl-gpui');
    const packaged=zip({[exe]:bytes(exe),[supervisor]:bytes(supervisor)});
    fs.writeFileSync(join(root,'launcher.zip'),packaged);
    const unpacked=join(root,'manual');
    execFileSync('pwsh',['-NoProfile','-Command',
      '[IO.Compression.ZipFile]::ExtractToDirectory($env:QA_PAIR,$env:QA_DIRECT)'],
      {env:{...process.env,QA_PAIR:join(root,'launcher.zip'),QA_DIRECT:unpacked}});
    const binary=join(unpacked,exe);
    const old=current(data);
    const reason=/需要服主套件 0\.1\.2/;
    const active=receipt(data,'active.json');
    assert.ok(!fs.existsSync(active));
    await test(binary,'manage',reason);
    fs.mkdirSync(dirname(active),{recursive:true});
    fs.writeFileSync(active,first);
    fs.writeFileSync(receipt(data,'latest.json'),first);
    await test(binary,'manage',reason);
    assert.equal(current(data),old);
    console.log('PASS direct unzipped launcher blocks old suite with absent or stale records');
    publish(2);
    fs.writeFileSync(local,files.get('suite.zip'));
    await test(binary,'local');
    await test(binary,'manage');
    console.log('PASS compatible suite at floor, real manager hello');
    const spec=JSON.parse(fs.readFileSync(join(root,'spec.json')));
    fs.writeFileSync(join(root,'suite.zip'),files.get('suite.zip'));
    spec.suite.version='0.1.2';
    const input=join(root,'direct.json');
    const request=join(root,'direct-payload.json');
    const issue=()=>execFileSync(process.execPath,['scripts/release/manifest.mjs','prepare',input,request],{env,stdio:'pipe'});
    fs.writeFileSync(input,JSON.stringify(spec));
    assert.throws(issue,/Launcher EXE min_suite differs/);
    assert.ok(!fs.existsSync(request));
    spec.min_suite='0.1.2';
    fs.writeFileSync(input,JSON.stringify(spec));
    issue();
    assert.equal(JSON.parse(fs.readFileSync(request)).min_suite,'0.1.2');
    console.log('PASS mismatched floor rejected before signing, matching EXE accepted');
  }else if(process.argv.includes('--fallback-only')){
    const {fallback}=await import('./fallback.mjs');
    await fallback({root,profile,publish,files,index,current,receipt,run,manager,version});
  }else{
  publish(1);
  const player=profile('player'), operator=profile('operator'), recovery=profile('recovery');
  await run('launcher',player);
  assert.deepEqual(hits,['/'+index,'/launcher.zip']);
  await run('busy',player,false);
  assert.ok(fs.existsSync(receipt(player,'pending.json')));
  await run('boot',player);
  assert.equal(fs.readFileSync(join(player,'ready'),'utf8'),version);
  assert.ok(!fs.existsSync(join(player,'server-suite/program/current')));
  console.log('PASS launcher pair, busy deferral, hidden workbench ready, zero suite downloads');
  const ui=await startReplay({binary:join(out,exe),profile:'player',output:join(root,'replay')});
  try{
    async function send(action){
      const reply=await ui.send(action);
      assert.ok(reply.ok,JSON.stringify(reply));
      return reply.result;
    }
    async function click(name){
      const target={by:'label',role:'Button',name};
      await send({op:'wait_for',target,timeout_ms:5000});
      await send({op:'click',target});
    }
    await send({op:'pause',ms:400});
    await click('服主套件');
    await send({op:'pause',ms:600});
    await send({op:'screenshot'});
    await click('下载套件');
    await click('确认安装套件');
    await send({op:'wait_for',target:{by:'label',role:'Button',name:'进入服主端'},timeout_ms:5000});
    await send({op:'screenshot'});
    console.log('PASS GPUI first-use signed suite installation');
  }finally{await ui.close()}
  const first=files.get(index);
  await run('suite',operator);
  const old=current(operator);
  await run('suite',recovery);
  hits.length=0;
  publish(2);
  await run('suite',operator);
  assert.notEqual(old,current(operator));
  await run('suite',operator);
  assert.deepEqual(hits,['/'+index,'/suite.zip','/'+index]);
  console.log('PASS first suite, independent upgrade, unchanged asset reused');
  publish(3);
  const before=current(operator);
  await run('coordinated',operator);
  await run('boot',operator);
  assert.notEqual(before,current(operator));
  assert.ok(fs.existsSync(receipt(operator,'active.json')));
  console.log('PASS coordinated launcher and suite activation');
  // Replay an interrupted publication on either side of the suite switch.
  const interrupted=profile('interrupted');
  fs.mkdirSync(receipt(interrupted,''),{recursive:true});
  const next=JSON.parse(files.get(index));
  for(const data of [operator,interrupted]){
    fs.writeFileSync(receipt(data,'transition.json'),JSON.stringify({prior:null,next,
      previous_suite:data===operator?before:null}));
    fs.writeFileSync(receipt(data,'active.json'),files.get(index));
  }
  await run('boot',interrupted,false);
  assert.ok(!fs.existsSync(receipt(interrupted,'active.json')));
  await run('boot',operator);
  assert.ok(!fs.existsSync(receipt(operator,'transition.json')));
  assert.ok(fs.existsSync(receipt(operator,'active.json')));
  console.log('PASS interrupted switch on either side of suite publication');
  publish(4,true);
  await run('coordinated',recovery);
  await run('boot',recovery,false);
  assert.equal(old,current(recovery));
  assert.ok(!fs.existsSync(receipt(recovery,'active.json')));
  const valid=files.get(index);
  files.set(index,first);
  await run('suite',recovery,false);
  files.set(index,Buffer.from(valid.toString().replace('QA 4','QA 5')));
  await run('suite',recovery,false);
  assert.equal(fs.readFileSync(join(recovery,'qa-only'),'utf8'),'unchanged');
  console.log('PASS invalid suite signature rollback, stale and modified index rejected');
  }
} finally {server.close()}
