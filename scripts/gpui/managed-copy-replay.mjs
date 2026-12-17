// Real controls and NTFS identities. Only touch the standard temporary recovery fixture.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { copyFile, mkdir, writeFile, unlink, readdir, readFile, stat } from "node:fs/promises";
import { join, resolve, dirname } from "node:path";
import { startReplay } from "./agent-client.mjs";
import { withTestWindow } from "../window-fixture.mjs";

const [binary, dest, variant] = process.argv.slice(2);
assert(binary && dest);
const out = resolve(dest);
await mkdir(out);
await withTestWindow(out, async (work) => {
  const data = join(work,"data");
  await mkdir(data);
  process.env.APPDATA=process.env.TMP=process.env.TEMP=data;
  process.env.YLMCL_REPLAY_LIBRARY="recovery";
  delete process.env.YLMCL_CURSEFORGE_API_KEY;
  const app=await startReplay({binary,profile:"player",output:join(data,"trace")});
  const send=async(op,args={})=>{
    const r=await app.send({op,...args});
    assert(r.ok,r.error);
    return r.result;
  };
  const id=id=>({by:"id",id});
  const pause=ms=>send("pause",{ms});
  const controls=async()=>(await send("inspect",{limit:200})).elements;
  const find=async key=>(await controls()).find(x=>x.id===key);
  const click=async key=>{
    await send("wait_for",{target:id(key),timeout_ms:4000});
    await pause(310);
    await send("click",{target:id(key)});
  };
  const shot=async key=>{
    await pause(400);
    await copyFile((await send("screenshot")).path,join(out,key+".png"));
    console.log(key);
  };
  const prefix=async p=>{
    const found=(await readdir(data)).filter(x=>x.startsWith(p));
    assert.equal(found.length,1);
    return join(data,found[0]);
  };
  try {
    const root=await prefix("ylmcl-games-");
    const profile=await prefix("ylmcl-ui-replay-");
    const instances=join(profile,"instances");
    const put=async(p,v)=>{await mkdir(dirname(p),{recursive:true});await writeFile(p,v)};
    const sha=b=>createHash("sha1").update(b).digest("hex");
    const blob=Buffer.alloc(131072,23);
    const hash=sha(blob);
    const obj="assets/objects/"+hash.slice(0,2)+"/"+hash;
    const index=JSON.stringify({objects:{"test.ogg":{hash,size:blob.length}}});
    const game=join(root,"白桦林",".minecraft");
    await put(join(game,obj),blob);
    await put(join(game,"assets/indexes/forest.json"),index);
    await put(join(game,"config/controls.txt"),"own");
    await put(join(game,"mods/local.jar"),"local");
    await put(join(game,"saves/home/level.dat"),"private");
    for(const version of ["1.21.1","1.20.1"]){
      const base=join(game,"versions",version,version);
      if(variant==="place"){
        for(const [item,val] of [["fern","f"],["hill","h"],["private","p"]])
          await put(join(dirname(base),"mods",item+".jar"),val.repeat(65536));
        await put(join(dirname(base),"config/detail.txt"),"config");
      }
      await put(base+".json",JSON.stringify({id:version,type:"release",mainClass:"net.minecraft.client.main.Main",assetIndex:{id:"forest",sha1:sha(index),size:index.length,url:"https://example.invalid/forest"},libraries:[]}));
      if(version==="1.21.1"){
        await put(base+".json",JSON.stringify({id:version,inheritsFrom:"1.20.1",type:"release",libraries:[]}));
        // Remove only the non-executable placeholder owned by this fixture.
        await unlink(base+".jar");
      }else await put(base+".jar","not executable");
    }
    const inode=async p=>{const s=await stat(p,{bigint:true});return [s.ino,s.nlink]};
    const before=await inode(join(game,obj));
    await send("resize",{width:1180,height:760});
    await click("first-library");
    await click("scan-folder");
    await pause(550);
    const candidate=(await controls()).find(x=>x.id?.startsWith("accept-library-candidate:")&&x.id.includes("白桦林"));
    assert(candidate);
    await click(candidate.id);
    await pause(690);
    const selected=async()=>(await send("inspect",{query:"player-stage"})).selected;
    const initial=await selected();
    const locals=(await readdir(instances)).filter(n=>n.startsWith("local-"));
    assert.equal(locals.length,2);
    assert(locals.includes(initial));
    await click("window-preferences");
    await click("存储中心");
    await shot("01-start");
    await click("manage-hardlinks");
    await shot("02-original");
    if(variant==="place"){
      const paths=file=>["1.21.1","1.20.1"].map(v=>join(game,"versions",v,file));
      const stats=async file=>Promise.all(paths(file).map(inode));
      const local=await stats("mods/fern.jar");
      const original=await stats("mods/hill.jar");
      const raw=await stats("mods/private.jar");
      const config=await stats("config/detail.txt");
      assert.notEqual(local[0][0],local[1][0]);
      const compare=async()=>{
        await pause(430);
        await send("click",{target:{by:"label",role:"ComboBox",name:"选择另一个实例"}});
        await click("option-"+locals.find(x=>x!==initial));
        await shot("03-verify");
        await click("place-review");
        await shot("04-options");
        assert((await find("place-apply")).disabled);
        const choices=(await controls()).filter(c=>c.label?.includes("mods/")&&c.id?.includes("place-file"));
        assert.equal(choices.length,2,JSON.stringify(choices));
        await click(choices.find(c=>c.label.includes("fern")).id);
        await shot("05-choice");
      };
      await compare();
      await put(paths("mods/fern.jar")[1],"changed");
      await click("place-apply");await shot("06-stale");
      assert(await find("sharing-error"));
      assert.deepEqual(await stats("mods/hill.jar"),original);
      assert.deepEqual(await stats("mods/fern.jar"),local);
      await put(paths("mods/fern.jar")[1],"f".repeat(65536));
      await compare();
      await click("place-apply");
      await shot("07-done");
      const [left,right]=await stats("mods/fern.jar");
      assert.deepEqual(left,right);assert.equal(left[1],3n);
      assert.deepEqual(await stats("mods/hill.jar"),original);
      assert.deepEqual(await stats("mods/private.jar"),raw);
      assert.deepEqual(await stats("config/detail.txt"),config);
      assert.deepEqual(await inode(join(game,obj)),before);
      assert.equal(await selected(),initial);
      assert.deepEqual((await readdir(instances)).filter(x=>x.startsWith("copy-")),[]);
      await click("sharing-audit");await pause(500);
      assert(!(await find("sharing-error")));
      await click("sharing-leave");await click("sharing-confirm");await shot("08-exit");
      const [one,two]=await stats("mods/fern.jar");assert.notEqual(one[0],two[0]);
      for(const p of paths("mods/fern.jar"))assert.equal(await readFile(p,"utf8"),"f".repeat(65536));
      console.log("PASS in-place, revision conflict, selected only, no whole game copy, user files untouched, verified exit");
      return;
    }
    await click("sharing-copy");
    await shot("03-review");
    await click("copy-details");
    await shot("04-file");
    const copies=async()=>(await readdir(instances)).filter(x=>x.startsWith("copy-i-"));
    assert.equal((await copies()).length,0);
    await put(join(game,"config/controls.txt"),"edited");
    await click("copy-confirm");
    await shot("05-changed");
    assert(await find("sharing-error"));
    assert.equal((await copies()).length,0);
    await click("sharing-copy");
    await click("copy-confirm");
    await shot("06-first");
    assert.equal((await copies()).length,1);
    const first=(await copies())[0];
    await click("sharing-next-copy");
    await click("option-"+locals.find(x=>x!==initial));
    await click("sharing-copy");
    await click("copy-confirm");
    await shot("07-second");
    const pair=await copies();
    assert.equal(pair.length,2);
    const paths=file=>pair.map(i=>join(instances,i,"game",file));
    const stats=async file=>Promise.all(paths(file).map(inode));
    const [a,b]=await stats(obj);
    assert.notEqual(a[0],b[0]);
    assert.deepEqual([a[1],b[1]],[1n,1n]);
    await send("click",{target:{by:"label",role:"ComboBox",name:"选择另一个实例"}});
    await click("option-"+first);
    await shot("08-enable");
    await click("sharing-deploy");
    await shot("09-done");
    const [c,d]=await stats(obj);
    assert.deepEqual(c,d);
    assert.equal(c[1],3n);
    for(const file of ["config/controls.txt","mods/local.jar"]){
      const [x,y]=await stats(file);
      assert.notEqual(x[0],y[0]);
      assert.notEqual(x[0],(await inode(join(game,file)))[0]);
    }
    for(const p of paths("saves/home/level.dat"))await assert.rejects(stat(p),{code:"ENOENT"});
    assert.equal(await readFile(join(game,"saves/home/level.dat"),"utf8"),"private");
    assert.deepEqual(await inode(join(game,obj)),before);
    assert.equal(await selected(),initial);
    await click("sharing-leave"); await click("sharing-confirm");
    await shot("10-exit");
    const [e,f]=await stats(obj);
    assert.notEqual(e[0],f[0]);
    console.log("PASS two local originals -> reviewed copies -> explicit sharing -> independent exit");
  } catch(e) {
    console.log((await controls()).filter(c=>c.id?.includes("sharing-")||c.id?.includes("place-")).map(c=>[c.id,c.label]));
    throw e;
  } finally { await app.close(); }
});
