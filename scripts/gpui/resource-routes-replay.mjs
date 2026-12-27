// Exercise navigation from a resource callback using isolated library and community fixtures.
import { startReplay } from "./agent-client.mjs";
import { withTestWindow } from "../window-fixture.mjs";
import { join, resolve } from "node:path";
import { mkdir, copyFile, writeFile, readFile, readdir, rename } from "node:fs/promises";
import assert from "node:assert/strict";
const [binary, out] = process.argv.slice(2);
assert(binary && out, "Pass a debug ui-replay executable and a fresh output directory");
const output = resolve(out);
await mkdir(output);
const retry = process.argv.includes("--retry");
for (const branch of retry ? ["twins"] : ["mod", "curse", "twins", "world"]) {
  const root = join(output, branch);
  await mkdir(root);
  await withTestWindow(root, async (work) => {
    // Cover both a normal profile and a long unprefixed Windows path.
    const data = branch === "twins" && process.platform === "win32"
      ? join(work, "data", "资料库-" + "very-long-profile-".repeat(Math.max(1, Math.ceil((197 - work.length) / 18))))
      : join(work, "data");
    await mkdir(data, { recursive: true });
    for (const k of ["TEMP", "TMP", "APPDATA"]) process.env[k] = data;
    process.env.YLMCL_REPLAY_LIBRARY = branch === "twins" ? "twins" : "installed";
    delete process.env.YLMCL_CURSEFORGE_API_KEY;
    delete process.env.YLMCL_REPLAY_OPERATOR;
    const app = await startReplay({ binary, profile: "player", output: join(root, "trace") });
    const id = (id) => ({ by: "id", id });
    const call = async (op, fields = {}) => {
      const r = await app.send({ op, ...fields });
      assert(r.ok, JSON.stringify(r).slice(-460));
      return r.result;
    };
    const pause = (ms) => call("pause", { ms });
    const wait = (name, state = "visible") =>
      call("wait_for", { target: id(name), state, timeout_ms: 4500 });
    const click = async (name) => {
      await wait(name);
      return call("click", { target: id(name) });
    };
    const label = async (name, role = "Button") =>
      call("click", { target: { by: "label", name, role } });
    const all = () => call("inspect", { limit: 200 });
    const catalog = async () => (await call("inspect", { query: "catalogue-lifecycle" })).catalog;
    const status = () => call("inspect", { query: "player-stage" });
    const ready = async () => {
      for (let n = 0; n < 90; n++) {
        if (!(await status()).busy) return;
        await pause(60);
      }
      assert.fail("library stayed busy");
    };

    const capture = async (name) => {
      await pause(420);
      const v = await all();
      assert(!v.active && !v.pressed);
      const f = await call("screenshot");
      await copyFile(f.path, join(root, name + ".png"));
      console.log(name, v.page);
      return v.elements;
    };
    try {
      await call("resize", { width: 1050, height: 700 });
      if (branch === "world") {
        await wait("play");
        const instance = (await status()).selected;
        const profiles = (await readdir(data)).filter(n => n.startsWith("ylmcl-ui-replay-"));
        assert.equal(profiles.length, 1);
        assert(/^i-[a-z0-9-]+$/.test(instance));
        const saves = join(data, profiles[0], "instances", instance, "game", "saves");
        const original = join(saves, "竹林");
        const saved = join(saves, "竹林旧进度");
        await mkdir(original, {recursive:true});
        await writeFile(join(original, "level.dat"), "original", {flag:"wx"});
        await click("game-catalog");
        await click("数据包");
        await wait("search-resources");
        await label("搜索数据包", "TextInput");
        await call("type", {text:"worldprobe"});
        await click("search-resources");
        await click("modrinth-v2:worldprobe");
        await click("file:worldfile");
        await wait("confirm-file","disabled");
        await pause(400);
        await label("目标世界", "ComboBox");
        await click("option-竹林");
        await capture("01-confirm");
        await rename(join(original, "level.dat"), join(original, "level.dat_old"));
        await writeFile(join(original,"level.dat"),"replaced", {flag:"wx"});
        await click("confirm-file");
        await wait("confirm-file","disabled");
        await pause(500);
        const replaced = await capture("01-level-changed");
        assert(replaced.some(e=>e.id==="confirm-file" && e.disabled));
        assert(!(await readdir(original)).includes("datapacks"));
        await label("目标世界","ComboBox");
        await click("option-竹林");
        await rename(original, saved);
        await mkdir(original);
        await writeFile(join(original, "level.dat"),"new world", {flag:"wx"});
        await click("confirm-file");
        await wait("confirm-file","disabled");
        await pause(500);
        const stale = await capture("02-cleared");
        assert(stale.some(e=>e.id==="confirm-file" && e.disabled));
        assert(stale.some(e=>e.id==="cancel-file" && !e.disabled));
        await label("目标世界","ComboBox");
        await wait("option-竹林旧进度");
        const choices=await capture("03-refreshed");
        assert(choices.some(e=>e.id==="option-竹林"));
        await click("option-竹林旧进度");
        await click("confirm-file");
        await wait("receipt-target");
        await capture("04-installed");
        assert.equal((await readFile(join(saved,"datapacks","moss.zip"))).toString("ascii",0,2), "PK");
        assert.deepEqual(await readdir(original), ["level.dat"]);
        assert.equal(await readFile(join(original,"level.dat"),"utf8"),"new world");
        assert.equal(await readFile(join(saved,"level.dat"),"utf8"),"replaced");
        assert.equal(await readFile(join(saved,"level.dat_old"),"utf8"),"original");
      } else if (branch === "mod" || branch === "curse") {
        await wait("play");
        await click("game-catalog");
        await click("模组");
        await wait("search-resources");
        await label("搜索模组", "TextInput");
        await call("type", { text: "memoryprobe" });
        await click("search-resources");
        await wait("modrinth-v2:memoryprobe");
        const before = await catalog();
        if (branch === "mod") {
          await click("modrinth-v2:memoryprobe");
          await click("file:memoryfile");
          await wait("get-compatible-instance");
          await capture("01-incompatible");
          await click("get-compatible-instance");
          await wait("latest:1.21.1");
          await capture("02-versions");
        } else {
          await wait("curseforge-settings");
          await capture("01-source");
          await click("curseforge-settings");
          await wait("configure-cf");
          await capture("02-credentials");
        }
        await click("nav-back");
        if (branch === "mod") {
          await wait("file:memoryfile");
          await wait("confirm-file", "absent");
          await capture("03-return");
          await click("resource-back");
        }
        await wait("modrinth-v2:memoryprobe");
        const matches = await capture("04-results");
        const after = await catalog();
        assert(matches.some((e) => e.id === "modrinth-v2:memoryprobe"));
        assert.equal(after.search_chars, "memoryprobe".length);
        assert.deepEqual(after.sources, before.sources);
        assert.equal(after.lifecycle.generation, before.lifecycle.generation);
        assert.deepEqual(after.anchor, before.anchor);
        await writeFile(join(root, "continuity.json"), JSON.stringify({ before, after }));
      } else if (branch === "twins") {
        await click("instance-library");
        await wait("library-search");
        const games = await capture("01-library");
        const second = games.find(
          (e) => e.id?.startsWith("library-play:") && e.label.includes("同名 2"),
        );
        const third = games.find((e) => e.id?.startsWith("choose-") && e.label.includes("山巅驿站"));
        const secondId = second.id.split(":")[1];
        await click(second.id);
        await wait("launch-completed-game");
        await click("player");
        await wait("play");
        await ready();
        await click(third.id);
        await ready();
        assert.equal("choose-" + (await status()).selected, third.id);
        await click("game-catalog");
        await click("材质包");
        await wait("search-resources");
        await label("搜索材质包", "TextInput");
        await call("type", { text: "mossprobe" });
        await click("search-resources");
        await click("modrinth-v2:mossprobe");
        await click("file:mossfile");
        await wait("confirm-file", "disabled");
        const prompt = await capture("02-target");
        assert(prompt.some((e) => e.id === "choose-install-target" && e.label.includes("2 份")));
        assert(!prompt.some((e) => e.id === "get-compatible-instance"));
        await label("目标实例", "ComboBox");
        const labels = await capture("03-choices");
        for (const idx of [1, 2]) assert(labels.some((x) => x.label?.includes("同名 " + idx)));
        await click("option-" + secondId);
        const picked = await capture("04-picked");
        assert(picked.some((e) => e.id === "selected-resource-game" && e.label.includes("同名 2")));
        assert(picked.some((e) => e.id === "confirm-file" && !e.disabled));
        const profiles = (await readdir(data)).filter((n) => n.startsWith("ylmcl-ui-replay-"));
        assert.equal(profiles.length, 1);
        assert(/^i-[a-z0-9-]+$/.test(secondId));
        const dir = join(data, profiles[0], "instances", secondId, "game", "resourcepacks");
        const target = join(dir, "moss.zip");
        const marker = "QA: an existing player file";
        if (retry) {
          await mkdir(dir, { recursive: true });
          await writeFile(target, marker, { flag: "wx" });
        }
        await click("confirm-file");
        await wait("confirm-file", "absent");
        await pause(300);
        if (retry) {
          await click("go-resource-task");
          await wait("重试任务");
          const failure = await capture("04-conflict");
          assert(failure.some(e => e.id === "task-problem-heading" && e.label === "已有同名文件"));
          assert(failure.some(e => e.id === "task-problem-help" && e.label.includes("moss.zip") && !e.label.includes(data)));
          assert(failure.some(e => e.id === "task-conflict-folder" && !e.disabled));
          assert(!failure.some(e => e.id === "task-error-raw"));
          assert.equal((await all()).notifications, 0, "a previous install must not cover a failure");
          await click("task-error-details");
          const expanded = await capture("04-technical");
          assert(expanded.some(e => e.id === "task-error-raw" && e.label.includes("not managed by this receipt")));
          // Intentionally leave this disclosure open. It belongs to this attempt only.
          assert.equal(await readFile(target, "utf8"), marker);
          await rename(target, target + ".qa-original");
          await click("重试任务");
          await wait("manage-completed");
          await click("nav-back");
        }
        await wait("receipt-target");
        await capture("04-installed");
        assert.equal((await all()).notifications, 0, "this project already shows its own receipt");
        await click("go-resource-task");
        await pause(410);
        assert.equal((await all()).page, "transfers");
        const task = await capture("04-task");
        assert(!task.some((e) => e.id === "task-error-raw" || e.id === "task-conflict-folder"));
        assert(task.some((e) => e.id === "task-title" && e.label.includes("同名 2")));
        // Retiring a task must preserve the file and its verified receipt.
        await call("resize", { width: 1050, height: 1000 });
        await click("remove-record");
        await click("confirm-remove-task");
        await wait("task-title", "absent");
        await click("nav-back");
        await wait("receipt-target");
        await wait("go-resource-task", "absent");
        await call("resize", { width: 1050, height: 700 });
        await click("receipt-target");
        await wait("back-instance");
        const manager = await capture("04-manager");
        assert.equal((await status()).managed, secondId);
        assert(manager.some((e) => e.id === "back-instance" && e.label === "返回资源详情"));
        await click("back-instance");
        await wait("resource-back");
        await click("resource-back");
        await click("resource-tools");
        await wait("close-receipts");
        const unopened = await capture("05-receipts");
        assert(!unopened.some((e) => e.id === "selected-receipts-game"));
        await label("管理资源的实例", "ComboBox");
        await capture("06-receipt-list");
        await click("option-" + secondId);
        const installed = await capture("07-receipt-picked");
        assert(installed.some((e) => e.id === "selected-receipts-game" && e.label.includes("同名 2")));
        const remove = installed.find((e) => e.id?.startsWith("ask-"));
        assert(remove);
        await click(remove.id);
        await capture("08-before-remove");
        const receiptId = remove.id.slice(4);
        await click("keep-" + receiptId);
        // An update can reuse the same slot and even the same payload. A
        // confirmation shown before that update must not remove the new one.
        await click(remove.id);
        const receiptPath = join(data, profiles[0], "acquisition", "receipts", receiptId + ".json");
        const current = JSON.parse(await readFile(receiptPath, "utf8"));
        assert.equal(current.receipt_id, receiptId);
        const next = {...current, file_id:"qa-new",version_id:"qa-new",installed_unix_ms:current.installed_unix_ms+1};
        const originalBytes = await readFile(target);
        await writeFile(receiptPath, JSON.stringify(next));
        await click("remove-" + receiptId);
        await wait("reload-receipts");
        await wait("remove-" + receiptId, "absent");
        assert.deepEqual(await readFile(target), originalBytes);
        assert.deepEqual(JSON.parse(await readFile(receiptPath,"utf8")),next);
        await capture("08-stale-resource");
        await click("reload-receipts");
        await wait(remove.id);
        const first = games.find(
          (e) => e.id?.startsWith("library-play:") && e.label.includes("同名 1"),
        );
        await label("管理资源的实例", "ComboBox");
        await click("option-" + first.id.split(":")[1]);
        const original = await capture("09-sibling");
        assert(original.some((e) => e.id === "selected-receipts-game" && e.label.includes("同名 1")));
        assert(!original.some((e) => e.id?.startsWith("ask-")));
        if (retry) assert.equal(await readFile(target + ".qa-original", "utf8"), marker);
        const readPack = async (instance) => {
          assert(/^i-[a-z0-9-]+$/.test(instance));
          return readFile(
            join(data, profiles[0], "instances", instance, "game", "resourcepacks", "moss.zip"),
          );
        };
        const content = await readPack(secondId);
        assert.equal(content.toString("ascii", 0, 2), "PK");
        assert(content.includes("pack.mcmeta"));
        await assert.rejects(readPack(first.id.split(":")[1]), { code: "ENOENT" });
        assert.equal((await status()).selected, third.id.slice(7));
        await writeFile(
          join(root, "targets.json"),
          JSON.stringify({
            selected: "second",
            firstAbsent: true,
            bytes: content.length,
            homeUnchanged: true,
          }),
        );
      }
    } catch (e) {
      try {
        await capture("error");
      } catch {}
      throw e;
    } finally {
      await app.close();
    }
  });
}
console.log(
  retry ? "PASS conflict protected original, task retry updated resource receipt for the second game" : "PASS incompatible game, credentials and back navigation, two same-name games, loopback install, stale world and receipt, explicit reselection",
);
