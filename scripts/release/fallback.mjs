// Focused exercise for the two installed-component pointers, offline fallback,
// and a real manager declining an update with an isolated console JVM running.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import {join} from 'node:path';
import {randomUUID} from 'node:crypto';
import {execFileSync} from 'node:child_process';

export async function fallback({root,profile,publish,files,index,current,receipt,run,manager,version}){
  const data=profile('fallback');
  const active=receipt(data,'active.json');
  const local=join(data,'local.zip');
  const status=receipt(data,'status.json');
  async function check(dir,expected){
    const before=current(dir);
    await run('fallback',dir);
    assert.match(fs.readFileSync(join(dir,'fallback.txt'),'utf8'),expected);
    assert.equal(current(dir),before);
    assert.equal(fs.readFileSync(join(dir,'qa-only'),'utf8'),'unchanged');
  }
  publish(1);
  const old=files.get(index);
  await run('suite',data);
  // The active launcher delivery is missing, so 0.1.0 has to run locally.
  fs.writeFileSync(active,old);
  await check(data,/^compatible$/);
  publish(2);
  await run('suite',data);
  await check(data,/^compatible$/);
  console.log('PASS independent protocol-1 versions remain compatible on fallback');

  const before=current(data);
  const binary=join(data,'server-suite/program',before,manager);
  const jdk=process.env.YLMCL_COMPAT_JDK || process.env.JAVA_HOME_17_X64 || process.env.JAVA_HOME;
  assert.ok(jdk,'Set YLMCL_COMPAT_JDK to a JDK 17');
  const tool=name=>join(jdk,'bin',name+'.exe');
  const fixture=join(root,'fixture');
  fs.mkdirSync(fixture);
  fs.writeFileSync(join(fixture,'server.properties'),'motd=qa\n');
  fs.writeFileSync(join(fixture,'Fixture.java'),`import java.io.*;
public class Fixture {
  public static void main(String[] args) throws Exception {
    System.out.println("Done (0.1s)! For help, type help");
    var in = new BufferedReader(new InputStreamReader(System.in));
    for (String s; (s=in.readLine())!=null;) if (s.equals("stop")) break;
  }
}`);
  const opts={cwd:fixture,windowsHide:true,timeout:15000};
  execFileSync(tool('javac'),['Fixture.java'],opts);
  execFileSync(tool('jar'),['cfe','server.jar','Fixture','Fixture.class'],opts);
  let id;
  function rpc(op,args={}){
    const reply=JSON.parse(execFileSync(binary,['request',join(data,'server-suite/data')],{
      ...opts,input:JSON.stringify({op,protocol:1,id,requestId:randomUUID(),...args})}));
    assert.equal(reply.error,undefined);
    return reply.value;
  }
  try{
    id=rpc('register',{root:fixture}).id;
    const {pid}=rpc('start',{jar:'server.jar',java:tool('java')});
    for(let i=0;i<60 && rpc('status').state!=='running';++i)
      await new Promise(r=>setTimeout(r,100));
    assert.equal(rpc('status').state,'running');
    publish(3);
    assert.match(await run('suite',data,false),/还有服务器在运行/);
    assert.equal(current(data),before);
    assert.equal(rpc('status').pid,pid);
    // The baseline launcher has no separate active slot for this trial.
    const saved=receipt(data,'saved-active.json');
    fs.renameSync(active,saved);
    await run('coordinated',data);
    await run('boot',data,false);
    assert.match(JSON.parse(fs.readFileSync(status)),/还有服务器在运行/);
    assert.ok(!fs.existsSync(active));
    fs.renameSync(saved,active);
    const attempted=JSON.parse(JSON.parse(old).payload).launcher.sha256;
    fs.renameSync(receipt(data,attempted),receipt(data,'failed-trial'));
    assert.equal(current(data),before);
    assert.equal(rpc('status').pid,pid);
    console.log('PASS live server veto includes reason, same pointer and JVM PID');
  }finally{
    if(id) rpc('stop');
  }
  await run('suite',data);
  assert.notEqual(current(data),before);
  const high=files.get(index);
  const strictZip=files.get('suite.zip');
  await check(data,/此套件要求启动器/);
  assert.deepEqual(fs.readFileSync(active),old);
  console.log('PASS independent stricter requirement gates only suite on old player');

  const coordinated=profile('coordinated');
  await run('coordinated',coordinated);
  await run('boot',coordinated);
  assert.equal(fs.readFileSync(join(coordinated,'ready'),'utf8'),version);
  const slot=JSON.parse(JSON.parse(high).payload).launcher.sha256;
  fs.renameSync(receipt(coordinated,slot),receipt(coordinated,'pair-unavailable'));
  await check(coordinated,/此套件要求启动器/);
  const journal=receipt(coordinated,'transition.json');
  const transition=JSON.stringify({prior:null,next:JSON.parse(high),previous_suite:null});
  fs.writeFileSync(journal,transition);
  await check(coordinated,/此套件要求启动器/);
  assert.ok(!fs.existsSync(journal));
  console.log('PASS coordinated switch and interrupted recovery with missing launcher');

  publish(4,false,'0.1.0');
  await run('suite',coordinated);
  await check(coordinated,/^compatible$/);
  assert.deepEqual(fs.readFileSync(receipt(coordinated,'active.json')),high);
  console.log('PASS older launcher record cannot over-restrict a compatible newer suite');

  // Same suite version but a different signed identity.
  publish(3,false,'0.1.0');
  fs.writeFileSync(local,files.get('suite.zip'));
  await run('local',data);
  await check(data,/^compatible$/);
  const strictLocal=profile('strict-local');
  fs.writeFileSync(join(strictLocal,'local.zip'),strictZip);
  await run('local',strictLocal);
  await check(strictLocal,/此套件要求启动器/);
  const sameVersion=current(data);
  fs.writeFileSync(local,strictZip);
  assert.match(await run('local-old',data,false),/此套件要求启动器/);
  assert.equal(current(data),sameVersion);
  fs.writeFileSync(receipt(data,'transition.json'),transition);
  await check(data,/恢复待核对/);
  assert.deepEqual(fs.readFileSync(active),old);
  console.log('PASS same-version different identity cannot complete recovery or overwrite working suite');

  const legacy=profile('legacy');
  publish(5,false,version,true);
  fs.writeFileSync(join(legacy,'local.zip'),files.get('suite.zip'));
  await run('local-old',legacy);
  await check(legacy,/^compatible$/);
  const online=profile('online-legacy');
  await run('suite',online);
  await check(online,/此套件要求启动器/);
  fs.writeFileSync(join(online,'server-suite/program',current(online),'origin.json'),'{}');
  await check(online,/旧套件的发行记录无法读取/);
  assert.ok(fs.existsSync(status));
  console.log('PASS historical local protocol-1 package and verified online legacy proof');
}
