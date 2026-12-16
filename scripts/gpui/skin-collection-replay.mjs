// No tokens. These names are fixture records in a disposable account index.
// Online actions are checked up to the final user gesture, without opening
// a browser, uploading an image or writing to the system clipboard.
import assert from "node:assert/strict";
import { mkdir, copyFile, readFile, writeFile, readdir } from "node:fs/promises";
import { join, resolve } from "node:path";
import { startReplay } from "./agent-client.mjs";
import { withTestWindow } from "../window-fixture.mjs";
import { fileURLToPath } from "node:url";

const [binary, out] = process.argv.slice(2);
assert(binary && out);
const output = resolve(out);
await mkdir(output);
const assets = fileURLToPath(new URL("../../frontend/public/minecraft/", import.meta.url));
await withTestWindow(output, async (work) => {
  const data = join(work, "data");
  await mkdir(data);
  process.env.APPDATA = process.env.TEMP = process.env.TMP = data;
  process.env.YLMCL_REPLAY_LIBRARY = "installed";
  delete process.env.YLMCL_REPLAY_OPERATOR;
  delete process.env.YLMCL_CURSEFORGE_API_KEY;
  const trace = join(data, "trace");
  const app = await startReplay({ binary, profile: "player", output: trace });
  const id = (id) => ({ by: "id", id });
  const call = async (op, fields = {}) => {
    const v = await app.send({ op, ...fields });
    assert(v.ok, v.error);
    return v.result;
  };
  const pause = (ms) => call("pause", { ms });
  const wait = (key, absent = false) => call("wait_for", { target: id(key), timeout_ms: 5000, absent });
  const all = async () => (await call("inspect", { limit: 180 })).elements;
  const find = async (key) => (await all()).find((x) => x.id === key);
  const click = async (key) => {
    await wait(key);
    await pause(205);
    const item = await find(key);
    assert(item && !item.disabled, key);
    await call("click", { target: id(key) });
  };
  const shot = async (name) => {
    await pause(400);
    const img = await call("screenshot");
    await copyFile(img.path, join(output, name + ".png"));
    console.log(name);
  };
  const choose = async (ix) => {
    await call("click", { target: { by: "label", role: "ComboBox", name: "换装目标" } });
    await wait("option-" + ix);
    if (ix === 2) await shot("05-recipients");
    await click("option-" + ix);
    await pause(220);
  };
  const status = () => call("inspect", { query: "player-stage" });
  try {
    await call("resize", { width: 1180, height: 804 });
    await wait("play");
    await pause(380);
    const game = (await status()).selected;
    const folders = (await readdir(data)).filter((n) => n.startsWith("ylmcl-ui-replay-"));
    assert.equal(folders.length, 1);
    const profile = join(data, folders[0]);
    const auth = join(profile, "auth");
    const index = join(auth, "accounts.json");
    const gallery = join(profile, "skins", "wardrobe");
    const files = join(trace, "drop-samples");
    await mkdir(files);
    await writeFile(join(files, ".ylmcl-test-root"), "");
    await mkdir(auth, { recursive: true });
    const actors = [
      ["offline", "Birch"],
      ["offline", "Cedar"],
      ["msa", "Chalice"],
      ["littleskin", "Chalice"],
    ].map(([provider, player_name], i) => {
      const player_uuid = String(i + 1).repeat(32);
      return {
        account_id: provider + "-" + player_uuid,
        player_uuid,
        player_name,
        needs_reauth: provider !== "offline",
      };
    });
    await writeFile(index, JSON.stringify({ schema_version: 1, generation: 1, accounts: actors }), {
      flag: "wx",
    });
    const originalIndex = await readFile(index);
    const samples = [
      ["初雪", "26.2/slim/ari.png"],
      ["熔岩", "26.2/wide/kai.png"],
      ["苔原", "26.2/wide/noor.png"],
      ["林间", "26.2/slim/zuri.png"],
    ];
    for (const [name, path] of samples) await copyFile(join(assets, path), join(files, name + ".png"));
    const drop = async (name) => {
      const result = await call("file_drop", { action: "shell", names: [name + ".png"] });
      assert(result.shell_copy);
    };
    await click("open-wardrobe");
    await wait("add-wardrobe-png");
    await shot("01-empty");
    await click("store-current-skin");
    await wait("save-skin-draft");
    await click("cancel-skin-draft");
    await wait("save-skin-draft", true);
    await assert.rejects(readdir(gallery), { code: "ENOENT" });
    await call("press", { key: "escape" });
    await wait("add-wardrobe-png", true);
    await pause(320);
    await drop("初雪");
    await click("drop-save-skin");
    await wait("save-skin-draft");
    await click("draft-slim");
    await shot("02-saving");
    await click("save-skin-draft");
    await wait("wear-saved-skin");
    await shot("03-first");
    const first = join(gallery, "初雪 - slim.png");
    assert.deepEqual(await readFile(first), await readFile(join(files, "初雪.png")));
    for (const [name] of samples.slice(1)) {
      await drop(name);
      await wait("save-skin-draft");
      if (name === "林间") await click("draft-slim");
      await click("save-skin-draft");
      await wait("wear-saved-skin");
      await pause(180);
    }
    await click("saved-skin-3");
    await shot("04-choose");
    assert((await find("saved-skin-3")).label.includes("初雪"));
    await choose(2);
    await click("wear-saved-skin");
    await wait("collection-result");
    await shot("06-worn");
    const equipped = (i) =>
      join(profile, "appearances", "offline-players", actors[i].player_uuid + ".json");
    const wearing = JSON.parse(await readFile(equipped(1), "utf8"));
    assert.equal(wearing.model, "slim");
    assert.deepEqual(Buffer.from(wearing.png), await readFile(first));
    await assert.rejects(readFile(equipped(0)), { code: "ENOENT" });
    await choose(3);
    const mojang = await find("wear-saved-skin");
    assert(mojang.label.includes("Minecraft"));
    await shot("07-microsoft");
    await choose(4);
    assert((await find("wear-saved-skin")).label.includes("LittleSkin"));
    await shot("08-littleskin");
    await call("resize", { width: 900, height: 620 });
    await shot("09-small");
    assert((await find("wear-saved-skin")).bounds.y + 36 <= 620);
    await call("resize", { width: 1180, height: 804 });
    await click("skin-current");
    await shot("10-controls");
    await call("press", { key: "escape" });
    await wait("wardrobe-to-accounts", true);
    await pause(340);
    await click("open-wardrobe");
    await wait("saved-skin-3");
    await shot("11-reopened");
    await click("saved-skin-3");
    await choose(1);
    await writeFile(first, await readFile(join(files, "林间.png")));
    await click("wear-saved-skin");
    await wait("collection-result");
    await shot("12-changed");
    assert((await find("collection-result")).label.includes("更改"));
    await assert.rejects(readFile(equipped(0)), { code: "ENOENT" });
    assert.deepEqual(await readFile(index), originalIndex);
    assert.equal((await status()).selected, game);
    await writeFile(
      join(output, "proof.json"),
      JSON.stringify({
        profiles: actors.length,
        images: samples.length,
        offlineAssigned: "Cedar",
        savedRaw: true,
        otherAbsent: true,
        overwrittenRefused: true,
        loginUnchanged: true,
        webActionsClicked: false,
      }),
    );
  } catch (e) {
    try {
      await shot("error");
      console.log(
        (await all())
          .map((x) => [x.id, x.label].join("="))
          .filter((x) => x.includes("skin") || x.includes("collect") || x.includes("option-"))
          .join(",")
          .slice(-900),
      );
    } catch {}
    throw e;
  } finally {
    await app.close();
  }
});
console.log(
  "PASS wardrobe save, real PNGs, model, non-active recipient, no web mutations, reload and stale file refusal",
);
