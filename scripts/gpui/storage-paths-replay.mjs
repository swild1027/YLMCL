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
for (const branch of ["changed", "normal"]) {
  const root = join(output, branch);
  await mkdir(root);
  await withTestWindow(root, async (work) => {
    const data = join(work, "data");
    await mkdir(data);
    process.env.APPDATA = process.env.TEMP = process.env.TMP = data;
    process.env.YLMCL_REPLAY_LIBRARY = "empty";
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
      await install();
      const one = await list();
      assert.equal(one.length, 1);
      await click("player");
      await wait("play");
      await pause(410);
      await install();
      const pair = await list();
      assert.equal(pair.length, 2);
      assert(pair.includes(one[0]));
      if (pair[1] === one[0]) pair.reverse();
      const game = (i) => join(rootGames, pair[i], "game");
      const mod = (i) => join(game(i), "mods", "moon.jar");
      const cfg = (i) => join(game(i), "config", "personal.txt");
      const marker = (i) => join(game(i), ".ylmcl", "managed-sharing.json");
      const ledger = join(profile, "managed-sharing", "ledger.json");
      const state = async (path) => {
        const s = await lstat(path, { bigint: true });
        assert(s.isFile() && !s.isSymbolicLink());
        return { id: s.dev + "-" + s.ino, links: Number(s.nlink), bytes: Number(s.size) };
      };
      const before = await Promise.all([state(mod(0)), state(mod(1))]);
      assert.notEqual(before[0].id, before[1].id);
      assert.deepEqual(
        before.map((v) => v.links),
        [1, 1],
      );
      assert.equal(before[0].bytes, n);
      await writeFile(cfg(0), "only-first");
      assert.equal(await readFile(cfg(1), "utf8"), "initial");
      await capture("01-installed");
      await click("manage-completed");
      await wait("open-storage-sharing");
      await capture("02-manager");
      if (branch === "normal") {
        await click("window-preferences");
        await click("存储中心");
        await wait("manage-hardlinks");
        await capture("02-file-modes");
        await click("manage-hardlinks");
        await wait("sharing-close");
        await pause(425);
        await send("click", {target:{by:"label",role:"ComboBox",name:"选择要管理的游戏"}});
        await click("option-" + pair[1]);
      } else {
        await click("open-storage-sharing");
      }
      await wait("sharing-close");
      await capture("03-storage");
      await send("click", { target: { by: "label", role: "ComboBox", name: "选择另一个实例" } });
      await wait("option-" + pair[0]);
      await capture("04-peer");
      assert(
        (await all()).some((e) => e.label?.includes("月桂林 · 同名 ")),
        "The other copy needs its ordinal",
      );
      await click("option-" + pair[0]);
      await wait("sharing-deploy");
      await capture("05-preview");
      const pathState = async rel => Promise.all([0,1].map(i => state(join(game(i),rel))));
      await assert.rejects(readFile(ledger), { code: "ENOENT" });
      if (branch === "changed") await writeFile(mod(1), other);
      await click("sharing-deploy");
      await wait(branch === "normal" ? "sharing-leave" : "sharing-error");
      await capture("06-deployment");
      const after = await Promise.all([state(mod(0)), state(mod(1))]);
      for(const rel of ["resourcepacks/night.zip","shaderpacks/clouds.zip","saves/world/level.dat","config/personal.txt"]){
        const files=await pathState(rel);
        assert.equal(files[0].id===files[1].id,branch==="normal" && rel.endsWith(".zip"),rel);
      }
      const book = await readFile(ledger, "utf8").then(JSON.parse, (e) => {
        if (e.code !== "ENOENT") throw e;
        return null;
      });
      const reports = (await all())
        .filter((c) => ["sharing-error", "sharing-progress", "sharing-unverified"].includes(c.id))
        .map((c) => c.label);
      const info = {
        before,
        after,
        reports,
        enabled: book?.enabled ?? false,
        enrolled: Object.keys(book?.instances ?? {}).length,
      };
      console.log(JSON.stringify(info));
      await writeFile(join(root, "observed.json"), JSON.stringify(info));
      if (branch === "changed") {
        assert.deepEqual(await readFile(mod(1)), other);
        assert.deepEqual(await readFile(mod(0)), bytes);
        assert.deepEqual(after, before);
        assert.equal(info.enabled, false);
        assert.equal(info.enrolled, 0);
        for (const i of [0, 1]) await assert.rejects(readFile(marker(i)), { code: "ENOENT" });
        assert(await get("sharing-error"));
        return;
      }
      assert.equal(after[0].id, after[1].id);
      assert.equal(after[0].links, 3);
      assert.equal(info.enrolled, 2);
      await assert.rejects(async () => {
        const file = await open(mod(1), "r+");
        await file.close();
      }, (e) => ["EPERM", "EACCES"].includes(e.code));
      await click("sharing-stop-new");
      await wait("sharing-confirm");
      await capture("06-global-scope");
      assert((await get("sharing-confirm")).label.includes("所有游戏"));
      await click("sharing-cancel-confirm");
      assert.equal(JSON.parse(await readFile(ledger, "utf8")).enabled, true);
      await click("sharing-leave");
      await click("sharing-confirm");
      await wait("sharing-resume");
      await capture("07-independent");
      const exit = await Promise.all([state(mod(0)), state(mod(1))]);
      assert.notEqual(exit[0].id, exit[1].id);
      assert.equal(exit[0].id, after[0].id);
      assert.deepEqual(
        exit.map((v) => v.links),
        [2, 1],
      );
      await assert.rejects(readFile(marker(1)), { code: "ENOENT" });
      await writeFile(mod(1), other);
      assert.deepEqual(await readFile(mod(0)), bytes);
      assert.equal(await readFile(cfg(0), "utf8"), "only-first");
      await writeFile(join(root, "independence.json"), JSON.stringify({ exit, otherUnchanged: true }));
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
  "PASS independent pack imports, stale confirmation, explicit NTFS sharing, per-instance exit and isolated writes",
);
