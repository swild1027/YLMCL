// Actual shell drop -> import receipt -> game management -> NTFS sharing -> independent files.
// Only generated archives and an isolated profile. Nothing is executable.
import { startReplay } from "./agent-client.mjs";
import { zip } from "./sample-zip.mjs";
import { withTestWindow } from "../window-fixture.mjs";
import assert from "node:assert/strict";
import { join, resolve } from "node:path";
import { open, mkdir, readdir, readFile, writeFile, copyFile, lstat } from "node:fs/promises";
const [binary, out] = process.argv.slice(2);
assert(binary && out);
const output = resolve(out);
await mkdir(output);
for (const branch of ["empty", "older"]) {
  const root = join(output, branch);
  await mkdir(root);
  await withTestWindow(root, async (work) => {
    const data = join(work, "data");
    await mkdir(data);
    process.env.APPDATA = process.env.TEMP = process.env.TMP = data;
    process.env.YLMCL_REPLAY_LIBRARY = "recovery";
    if (branch==="empty") process.env.YLMCL_REPLAY_STOP_LINKS="1";
    delete process.env.YLMCL_CURSEFORGE_API_KEY;
    delete process.env.YLMCL_REPLAY_OPERATOR;
    const trace = join(data, "trace");
    const files = join(trace, "drop-samples");
    const app = await startReplay({ binary, profile: "player", output: trace });
    const id = (id) => ({ by: "id", id });
    const send = async (op, args = {}) => {
      const r = await app.send({ op, ...args });
      assert(r.ok, r.error);
      return r.result;
    };
    const wait = (key, absent = false) =>
      send("wait_for", { target: id(key), timeout_ms: 5000, absent });
    const pause = (ms) => send("pause", { ms });
    const all = async () => (await send("inspect", { limit: 200 })).elements;
    const get = async (key) => (await all()).find((e) => e.id === key);
    const click = async (key) => {
      await wait(key);
      await pause(305);
      const e = await get(key);
      assert(e && !e.disabled, key);
      await send("click", { target: id(key) });
    };
    const capture = async (key) => {
      await pause(395);
      const f = await send("screenshot");
      await copyFile(f.path, join(root, key + ".png"));
      console.log(branch, key);
    };
    try {
      await send("resize", { width: 1190, height: 880 });
      await mkdir(files);
      await writeFile(join(files, ".ylmcl-test-root"), "");
      const n = 2 * 1024 * 1024;
      const bytes = Buffer.alloc(n, 0x3a);
      const other = Buffer.alloc(n, 0x63);
      const pack = zip({
        "modrinth.index.json": JSON.stringify({
          formatVersion: 1,
          game: "minecraft",
          versionId: "one",
          name: "月桂林",
          files: [],
          dependencies: { minecraft: "1.21.1" },
        }),
        "overrides/mods/moon.jar": bytes,
        "overrides/resourcepacks/night.zip": zip({"pack.mcmeta":"{}"}),
        "overrides/shaderpacks/clouds.zip": zip({"shaders/composite.fsh":"sample"}),
        "overrides/saves/world/level.dat": Buffer.from("player data"),
        "overrides/config/personal.txt": "initial",
      });
      await writeFile(join(files, "月桂林.mrpack"), pack);
      const profiles = (await readdir(data)).filter((x) => x.startsWith("ylmcl-ui-replay-"));
      assert.equal(profiles.length, 1);
      const profile = join(data, profiles[0]);
      const rootGames = join(profile, "instances");
      const list = async () =>
        (await readdir(rootGames, { withFileTypes: true }))
          .filter((e) => e.isDirectory() && !e.isSymbolicLink() && !e.name.startsWith("."))
          .map((e) => e.name)
          .sort();
      const install = async () => {
        const gesture = await send("file_drop", { action: "shell", names: ["月桂林.mrpack"] });
        assert(gesture.shell_copy);
        await wait("pack-recognized");
        await click("pack-install");
        await wait("pack-install", true);
        await wait("launch-completed-game");
        await pause(430);
      };
      const storage=async()=>{
        await click("window-preferences");
        await click("存储中心");
        await wait("automatic-sharing");
        await pause(500);
      };
      if(branch==="empty"){
        const [recovery]=(await readdir(data)).filter(name=>name.startsWith("ylmcl-games-"));
        const versions=join(data,recovery,"白桦林",".minecraft","versions");
        const gameFiles=[];
        for(const v of ["1.21.1","1.20.1","1.19.4","1.18.2"]){
          const dir=join(versions,v);
          await mkdir(join(dir,"mods"),{recursive:true});
          if(v!=="1.21.1"){
            await writeFile(join(dir,v+".json"),JSON.stringify({id:v,type:"release",mainClass:"net.minecraft.client.main.Main",libraries:[]}));
            await writeFile(join(dir,v+".jar"),"fixture");
          }
          const file=join(dir,"mods/fern.jar");await writeFile(file,"f".repeat(65536));gameFiles.push(file);
          await writeFile(join(dir,"mods/untouched.jar"),"private");
          await mkdir(join(dir,"config"));await writeFile(join(dir,"config/local.txt"),"independent");
          if(v!=="1.18.2")await writeFile(join(dir,v==="1.21.1"?"mods/renamed.jar":"mods/hill.jar"),"h".repeat(65536));
        }
        await send("resize",{width:1050,height:710});
        await storage();
        await capture("01-empty");
        await click("automatic-sharing");
        await capture("02-consent");
        await click("automatic-cancel");
        await pause(250);
        assert(!(await get("automatic-sharing")).checked);
        await click("automatic-sharing");
        await click("automatic-confirm");
        await capture("03-on");
        assert((await get("automatic-sharing")).checked);
        await click("storage-add-root");
        await wait("dedup-all");
        await capture("04-registered");
        await click("dedup-all");
        await capture("05-selection");
        await click("dedup-scan");
        await wait("dedup-verify");
        await capture("06-local");
        assert((await get("dedup-apply")).disabled);
        await click("dedup-verify");
        await wait("dedup-verify",true);
        await wait("dedup-apply");await capture("07-sources");
        assert((await get("dedup-apply")).disabled);
        const hit=(await all()).find(c=>c.id?.startsWith("dedup-file")&&(c.label?.includes("hill.jar")||c.label?.includes("renamed.jar")));
        assert(hit);
        await click(hit.id);await capture("08-checked");
        for(const file of gameFiles)assert.equal((await lstat(file)).nlink,1);
        await click("dedup-apply");
        await wait("dedup-cancel"); await capture("08-verifying");
        await click("dedup-cancel");
        await wait("dedup-finish");await capture("08-cancelled");
        assert((await get("dedup-complete")).label.includes("取消"));
        for(const file of gameFiles){
          if(!file.includes("1.18.2"))assert.equal((await lstat(join(file,file.includes("1.21.1")?"../renamed.jar":"../hill.jar"))).nlink,1);
        }
        await click("dedup-finish");
        await click("dedup-games");await click("dedup-all");await click("dedup-scan");
        await click("dedup-verify");await wait("dedup-verify",true);await wait("dedup-apply");
        const again=(await all()).find(c=>c.id?.startsWith("dedup-file")&&(c.label?.includes("hill.jar")||c.label?.includes("renamed.jar")));
        assert(again);
        await click(again.id);await click("dedup-apply");
        await wait("dedup-finish");await capture("09-done");
        const identities=[];
        for(const file of gameFiles){
          assert.equal((await lstat(file)).nlink,1);
          assert.equal((await lstat(join(file,"../untouched.jar"))).nlink,1);
          assert.equal((await lstat(join(file,"../../config/local.txt"))).nlink,1);
          if(!file.includes("1.18.2")){
            const link=await lstat(join(file,file.includes("1.21.1")?"../renamed.jar":"../hill.jar"),{bigint:true});
            assert.equal(link.nlink,4n);identities.push(link.ino);
          }
        }
        assert.equal(new Set(identities).size,1);
        await click("dedup-finish");
        await wait("dedup-games");
        await click("dedup-games");
        await click("dedup-all");await click("dedup-scan");
        await wait("dedup-amount");await capture("10-repeat");
        assert(!(await all()).some(c=>c.label?.includes("hill.jar")));
        await click("dedup-back");await click("dedup-close");
        return;
      }
      const home=async()=>{await click("player");await wait("play");await pause(440)};
      await install();
      const [old]=await list();
      const file=(i,rel="mods/moon.jar")=>join(rootGames,i,"game",rel);
      const inode=async (i,rel)=>{let x=await lstat(file(i,rel),{bigint:true});return [x.ino,x.nlink]};
      const prior=await inode(old);
      await storage();
      await click("automatic-sharing");await click("automatic-confirm");await pause(420);
      assert((await get("automatic-sharing")).checked);
      await home();
      await install();
      const first=(await list()).find(x=>x!==old);
      assert.equal((await inode(first))[1],1n);
      assert.deepEqual(await inode(old),prior);
      await home();await install();
      const second=(await list()).find(x=>x!==old&&x!==first);
      const pair=await Promise.all([inode(first),inode(second)]);
      console.log("automatic pair",pair);
      assert.equal(pair[0][1],3n);assert.deepEqual(pair[0],pair[1]);
      for(const rel of ["config/personal.txt","saves/world/level.dat"]){
        assert.notEqual((await inode(first,rel))[0],(await inode(second,rel))[0]);
      }
      assert.deepEqual(await inode(old),prior);
      await storage();await capture("05-auto");
      assert((await get("automatic-sharing")).checked);
      await click("automatic-sharing");await capture("06-stopped");
      assert(!(await get("automatic-sharing")).checked);
      await home();await install();
      const fourth=(await list()).find(x=>![old,first,second].includes(x));
      assert.equal((await inode(fourth))[1],1n);
      assert.deepEqual(await inode(first),pair[0]);
      assert.deepEqual(await inode(old),prior);
    } catch (e) {
      try {
        await capture("error");
        console.log(
          (await all())
            .map((c) => c.id)
            .join(",")
            .slice(-680),
        );
      } catch {}
      throw e;
    } finally {
      await app.close();
    }
  });
}
console.log(
  "PASS empty storage entry, future-only automatic enrollment and retained independent files",
);
