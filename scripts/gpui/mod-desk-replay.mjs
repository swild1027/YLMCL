// Production controls in a temporary player profile. JARs contain JSON only.
import assert from "node:assert/strict";
import { mkdir, readFile, readdir, rename, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { playerReplay } from "./player-replay.mjs";
import { zip } from "./sample-zip.mjs";

const { app, root, click, wait, player, shot } = await playerReplay("installed");
const same = async (file, bytes) => assert.deepEqual(await readFile(file), bytes);
const absent = file => assert.rejects(readFile(file), { code: "ENOENT" });
const write = (file, bytes) => writeFile(file, bytes, { flag: "wx" });
const jar = (id, name, version, depends = {}) => zip({
  "fabric.mod.json": JSON.stringify({ schemaVersion: 1, id, name, version, depends }),
});

try {
  const id = (await player()).selected;
  const profiles = (await readdir(root)).filter(s => s.startsWith("ylmcl-ui-replay-"));
  assert.equal(profiles.length, 1);
  assert(/^i-[a-f0-9-]+$/.test(id));
  const dir = join(root, profiles[0], "instances", id, "game", "mods");
  await mkdir(dir, { recursive: true });
  const api = join(dir, "01-fir-api-1.21.1.jar");
  const map = join(dir, "02-atlas-1.21.1.jar");
  const sky = join(dir, "03-skylight-1.21.1.jar");
  const old = jar("fir", "冷杉前置库", "1.0.0"), replacement = jar("fir", "冷杉前置库", "2.0.0");
  const dependent = jar("atlas", "林间地图", "3.2.4", { fir: "*" });
  const disabled = jar("sky", "云层光照", "1.6");
  await write(api, old);
  await write(map, dependent);
  await write(sky + ".disabled", disabled);
  const titles = ["地形探索与建筑生成扩展 · 林间溪谷和雪山群系的兼容性补丁", "更好的箱子", "村庄故事", "草地微风", "旅行背包"];
  for (let i = 0; i < 21; i++) {
    await write(join(dir, String(10+i) + "-woodland-" + i + ".jar"), jar("item" + i, titles[i%5] + " " + (i+1), "1.0.0"));
  }
  await click("instance-library");
  await click("choose-" + id);
  await wait("back-instance");
  await click("Mod 管理");
  await wait("select-visible-mods");
  const initial = await shot("01-library");
  const first = initial.find(c => c.id?.startsWith("mod-row-") && c.label?.includes("冷杉前置库"));
  assert(first?.checked === true, JSON.stringify(first));
  await click("select-visible-mods");
  await click("mods-disabled");
  await wait("enable-selected-mods");
  let list = await shot("02-scope");
  const button = id => list.find(c => c.id === id);
  assert(button("enable-selected-mods").label.includes("1 项"));
  assert(!button("disable-selected-mods"));
  assert(button("clear-hidden-mods").label.includes("23 项"));
  await click("clear-hidden-mods");
  await wait("clear-hidden-mods", "absent");
  await click("enable-selected-mods");
  await wait("undo-mod-toggle");
  await same(sky, disabled);
  await same(api, old);
  await same(map, dependent);
  await shot("03-enabled");
  await click("undo-mod-toggle");
  await wait("enable-selected-mods", "absent");
  await wait("mods-notice");
  await same(sky + ".disabled", disabled);
  await absent(sky);
  await click("mods-all");
  await wait(first.id, "checked");
  await click(first.id);
  await wait("mod-impact-cancel");
  list = await shot("04-impact");
  assert(button("mod-impact").label.includes("林间地图"));
  await same(api, old);
  await click("mod-impact-cancel");
  await wait("mod-impact-cancel", "absent");
  await same(api, old);
  await click(first.id);
  await wait("mod-impact-cancel");
  await click("mods-disabled");
  await wait("mod-impact-proceed", "absent");
  list = await shot("04b-scope-changed");
  assert(button("mods-notice").label.includes("已取消"));
  await same(api, old);
  await click("mods-all");
  await wait(first.id, "checked");
  await click(first.id);
  await click("mod-impact-proceed");
  await wait(first.id, "unchecked");
  await wait("undo-mod-toggle");
  await same(api + ".disabled", old);
  await same(map, dependent);
  await shot("05-undo");
  await click("undo-mod-toggle");
  await wait(first.id, "checked");
  await same(api, old);
  await absent(api + ".disabled");
  assert.equal(old.length, replacement.length);
  await rename(api, api + ".original");
  await write(api, replacement);
  await click(first.id);
  await wait("mods-error");
  list = await shot("06-replaced");
  assert(button("mods-error").label.includes("变化"));
  assert(!button("undo-mod-toggle"));
  await same(api, replacement);
  await same(api + ".original", old);
  await absent(api + ".disabled");
  await same(sky + ".disabled", disabled);
  assert.equal((await player()).selected, id);
  console.log("PASS: selection, hidden rows, dependency review, cancel, apply, undo, stale file and user choice");
} catch (error) {
  const current = await shot("error").catch(() => []);
  console.error(current.filter(e => e.id?.includes("mod")).slice(0, 19).map(c=>[c.id, c.label, c.checked]));
  throw error;
} finally {
  await app.close();
}
