// Continue a saved game without creating a duplicate. No game process is started.
import { startReplay } from "./agent-client.mjs";
import { withTestWindow } from "../window-fixture.mjs";
import { join, resolve } from "node:path";
import { mkdir, copyFile, writeFile, readdir } from "node:fs/promises";
import assert from "node:assert/strict";
const [binary, out] = process.argv.slice(2);
assert(binary && out, "Pass a debug ui-replay executable and a fresh output directory");
const output = resolve(out);
await mkdir(output);
for (const branch of ["download", "form", "home", "back", "renamed", "another", "changed"]) {
  const root = join(output, branch);
  await mkdir(root);
  await withTestWindow(root, async (work) => {
    const data = join(work, "data");
    await mkdir(data);
    for (const k of ["TEMP", "TMP", "APPDATA"]) process.env[k] = data;
    process.env.YLMCL_REPLAY_LIBRARY = "empty";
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
    const all = () => call("inspect", { limit: 200 });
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
      await call("resize", { width: 900, height: 620 });
      await click("first-download");
      await click("latest:1.21.1");
      if (branch === "download") {
        for (const pass of [1, 2]) {
          if (pass === 2) await pause(5000); // let the transient completion toast leave the form
          const plan = await capture("install-" + pass);
          const action = plan.find(e => e.id === "create-install");
          assert.equal(action.label, "下载并安装");
          assert(!action.disabled);
          assert(!plan.some(e => e.id === "open-created-job" || e.id === "open-created"));
          await click("create-install");
          await wait("launch-completed-game");
          await capture("receipt-" + pass);
          await click("nav-back");
          await wait("create-install");
        }
        await click("instance-library");
        await wait("library-search");
        const rows = (await capture("two-games")).filter(e => e.id?.startsWith("library-play:"));
        assert.equal(new Set(rows.map(e => e.id)).size, 2);
        assert(rows.every(e => e.label.startsWith("启动游戏")));
        return;
      }
      await click("only-create");
      await wait("open-created");
      const saved = await capture("01-created");
      const button = saved.find((e) => e.id === "create-install");
      assert.equal(button.label, "安装这份游戏");
      assert(button.bounds.y + button.bounds.height <= 620);
      assert(!saved.find((e) => e.id === "only-create"));
      const profiles = (await readdir(data)).filter((n) => n.startsWith("ylmcl-ui-replay-"));
      assert.equal(profiles.length, 1);
      const library = join(data, profiles[0], "instances");
      const games = async () => (await readdir(library)).filter((n) => n.startsWith("i-"));
      const before = await games();
      assert.equal(before.length, 1);
      const id0 = before[0];
      const more = ["another", "renamed", "changed"].includes(branch);
      if (branch === "home") {
        await click("open-created");
        await wait("play");
        const active = await capture("02-home");
        assert.equal(active.find((e) => e.id === "play")?.label, "安装游戏");
        assert.equal((await call("inspect", { query: "player-stage" })).selected, id0);
        await click("play");
      } else {
        if (branch === "back" || branch === "changed") {
          await click("return-game-list");
          await wait("latest:1.21.1");
          if (branch === "back") {
            await click("latest:1.21.1");
            await wait("open-created");
          } else {
            await call("click", { target: { by: "label", name: "搜索游戏版本", role: "TextInput" } });
            await call("type", { text: "1.20.1" });
            await wait("search:1.20.1");
            await capture("02-versions");
            await click("search:1.20.1");
          }
        }
        if (branch === "another") {
          await click("create-another");
          await wait("only-create");
        }
        if (branch === "renamed") {
          await call("click", { target: { by: "label", name: "实例名称（可选）", role: "TextInput" } });
          await call("type", { text: "备份版" });
          await wait("only-create");
        }
        const plan = await capture("03-before-install");
        const action = plan.find((e) => e.id === "create-install");
        assert.equal(
          action.label,
          branch === "another" ? "下载并安装" : more ? "另建并安装" : "安装这份游戏",
        );
        assert(!action.disabled);
        assert.deepEqual(await games(), before);
        await click("create-install");
      }
      await wait("launch-completed-game");
      await capture("04-receipt");
      if (branch === "form") {
        await click("nav-back");
        await wait("create-install");
        const submitted = await capture("05-fresh");
        const action = submitted.find(e => e.id === "create-install");
        assert.equal(action.label, "下载并安装");
        assert(!action.disabled);
        assert(!submitted.some(e => e.id === "open-created-job" || e.id === "open-created"));
        assert.deepEqual(await games(), before);
      }
      await click("instance-library");
      await wait("library-search");
      const list = await capture("06-library");
      const rows = list.filter((e) => e.id?.startsWith("library-play:"));
      assert.equal(rows.length, more ? 2 : 1);
      const ids = await games();
      assert.equal(ids.length, rows.length);
      const original = rows.find((e) => e.id === "library-play:" + id0);
      assert(original.label.startsWith(more ? "安装游戏" : "启动游戏"));
      const installed = rows.filter((e) => e.label.startsWith("启动游戏"));
      assert.equal(installed.length, 1);
      const same = installed[0].id === "library-play:" + id0;
      assert.equal(same, !more);
      await writeFile(
        join(root, "result.json"),
        JSON.stringify({ branch, count: ids.length, sameId: same }),
      );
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
  "PASS repeated installation, continue from form, home and back, fresh install after handoff, changed details and explicit independent copy",
);
