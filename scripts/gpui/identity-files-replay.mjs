// Separate, disposable player identity and the real install transaction.
// No account login, no real files, no game process.
import assert from "node:assert/strict";
import { mkdir, copyFile, readFile, writeFile, readdir } from "node:fs/promises";
import { join, resolve } from "node:path";
import { startReplay } from "./agent-client.mjs";
import { withTestWindow } from "../window-fixture.mjs";
const [binary, out] = process.argv.slice(2);
assert(binary && out);
const root = resolve(out);
await mkdir(root);
await withTestWindow(root, async (work) => {
  const data = join(work, "data");
  await mkdir(data);
  process.env.APPDATA = process.env.TMP = process.env.TEMP = data;
  process.env.YLMCL_REPLAY_LIBRARY = "installed";
  delete process.env.YLMCL_REPLAY_OPERATOR;
  delete process.env.YLMCL_CURSEFORGE_API_KEY;
  const app = await startReplay({ binary, profile: "player", output: join(root, "trace") });
  const id = (id) => ({ by: "id", id });
  const call = async (op, fields = {}) => {
    const reply = await app.send({ op, ...fields });
    assert(reply.ok, reply.error);
    return reply.result;
  };
  const pause = (ms) => call("pause", { ms });
  const wait = (key, absent = false) => call("wait_for", { target: id(key), timeout_ms: 5000, absent });
  const click = async (key) => {
    await wait(key);
    await pause(230);
    await call("click", { target: id(key) });
  };
  const status = () => call("inspect", { query: "player-stage" });
  const all = async () => (await call("inspect", { limit: 190 })).elements;
  const shot = async (key) => {
    await pause(460);
    const f = await call("screenshot");
    await copyFile(f.path, join(root, key + ".png"));
    console.log(key);
  };
  const field = (name) => call("click", { target: { by: "label", name } });
  try {
    await call("resize", { width: 1140, height: 876 });
    await wait("play");
    const original = (await status()).selected;
    const profiles = (await readdir(data)).filter((n) => n.startsWith("ylmcl-ui-replay-"));
    assert.equal(profiles.length, 1);
    const profile = join(data, profiles[0]);
    const games = join(profile, "instances");
    const read = async () => JSON.parse(await readFile(join(games, original, "instance.json"), "utf8"));
    const before = await read();
    const other = (await readdir(games)).find((v) => v !== original && v.startsWith("i-"));
    const otherBefore = await readFile(join(games, other, "instance.json"));
    await click("manage-" + original);
    await click("设置");
    await wait("view-launch-defaults");
    await pause(530);
    await field("版本登录方式");
    await click("option-offline");
    await wait("save-version-login");
    const type = async (text) => {
      await field("这份游戏的离线玩家名");
      await call("press", { key: "ctrl-a" });
      await call("type", { text });
      await pause(190);
    };
    await type("Moss");
    await shot("01-choice");
    await click("discard-login");
    await wait("save-version-login", true);
    assert.deepEqual(await read(), before);
    await field("版本登录方式");
    await click("option-offline");
    await wait("save-version-login");
    await type("Laurel");
    await click("save-version-login");
    await wait("save-version-login", true);
    await shot("02-saved");
    const after = await read();
    assert.equal(after.identity.name, "Laurel");
    assert.notEqual(after.identity.uuid, before.identity.uuid);
    assert.deepEqual(after.components, before.components);
    await click("player");
    await wait("play");
    await shot("03-home");
    await click("manage-" + original);
    await wait("review-game-files");
    await click("review-game-files");
    await wait("confirm-game-repair");
    await shot("04-review");
    assert(
      !(await all()).some((e) => e.id === "game-file-options"),
      "vanilla has no external installer",
    );
    await click("cancel-game-repair");
    await wait("confirm-game-repair", true);
    assert.deepEqual(await read(), after);
    await pause(270);
    await click("review-game-files");
    await click("confirm-game-repair");
    await wait("launch-completed-game");
    await shot("05-complete");
    const fixed = await read();
    assert.equal(fixed.id, original);
    assert.deepEqual(fixed.components, before.components);
    assert.deepEqual(fixed.identity, after.identity);
    assert.deepEqual(await readFile(join(games, other, "instance.json")), otherBefore);
    await writeFile(
      join(root, "result.json"),
      JSON.stringify({
        sameGame: true,
        componentsUnchanged: true,
        offlineIdentityRetained: true,
        otherUntouched: true,
      }),
    );
  } catch (e) {
    try {
      await shot("error");
      console.log(
        (await all())
          .map((v) => v.id)
          .join(",")
          .slice(-650),
      );
    } catch {}
    throw e;
  } finally {
    await app.close();
  }
});
console.log(
  "PASS offline identity cancelled and saved, reviewed game files cancelled and filled, sibling and components untouched",
);
