import assert from "node:assert/strict";
import { copyFile, mkdir } from "node:fs/promises";
import { join, resolve } from "node:path";
import { startReplay } from "./agent-client.mjs";

export async function playerReplay(variant) {
  const [binary, output, mode] = process.argv.slice(2);
  assert(binary && output);
  const root = resolve(output);
  await mkdir(root);
  process.env.TEMP = process.env.TMP = process.env.APPDATA = root;
  delete process.env.YLMCL_CURSEFORGE_API_KEY;
  process.env.YLMCL_REPLAY_LIBRARY = variant;
  const app = await startReplay({ binary, profile: "player", output: join(root, "trace") });
  const call = async (op, args = {}) => {
    const answer = await app.send({ op, ...args });
    assert(answer.ok, JSON.stringify(answer).slice(-600));
    return answer.result;
  };
  const target = id => ({ by: "id", id });
  const wait = (id, state = "visible") => call("wait_for", { target: target(id), state, timeout_ms: 5000 });
  const click = async id => { await wait(id); await call("click", { target: target(id) }); };
  const controls = async () => (await call("inspect", { limit: 200 })).elements;
  const player = () => call("inspect", { query: "player-stage" });
  const shot = async tag => {
    await call("pause", { ms: 280 });
    await copyFile((await call("screenshot")).path, join(root, tag + ".png"));
    return controls();
  };
  try {
    await wait("play");
    await call("resize", mode === "compact" ? { width: 900, height: 620 } : { width: 1180, height: 820 });
    if (mode === "light") {
      await click("window-preferences");
      await click("外观");
      await wait("effects-guide");
      await call("click", { target: { by: "label", name: "浅色" } });
      for (let i = 0; i < 40 && (await player()).effects.color !== "light"; i++) await call("pause", { ms: 80 });
      assert.equal((await player()).effects.color, "light");
      await click("player");
      await wait("play");
    }
    return { app, root, call, click, wait, player, controls, shot };
  } catch (error) {
    await app.close();
    throw error;
  }
}
