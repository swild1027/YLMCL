import assert from "node:assert/strict";
import { mkdir, writeFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { startReplay } from "./agent-client.mjs";

const [binary, output, theme] = process.argv.slice(2);
assert.ok(binary && output, "Usage: launch-lifecycle-replay.mjs <replay exe> <new output>");
const root = resolve(output);
await mkdir(root);
const id = id => ({ by: "id", id });
const label = name => ({ by: "label", name });
const session = await startReplay({ binary, profile: "player", output: join(root, "replay") });
const call = async (action) => {
  const response = await session.send(action);
  assert.equal(response.ok, true, JSON.stringify(response));
  return response.result;
};
const click = target => call({ op: "click", target });
const wait = target => call({ op: "wait_for", target, timeout_ms: 5000 });
const waitClosed = () => call({
  op: "wait_for", target: id("keep-ui-for-managed-server"), absent: true, timeout_ms: 5000,
});
try {
  await call({ op: "resize", width: 1280, height: 820 });
  await click(id("window-preferences"));
  if (theme === "light") {
    await click(label("外观"));
    await call({ op: "move", target: { by: "point", x: 0.83, y: 0.83 } });
    await call({ op: "scroll", dx: 0, dy: -640 });
    await wait(id("浅色"));
    await click(id("浅色"));
    await call({ op: "pause", ms: 350 });
  }
  await click(label("启动器窗口"));
  const settings = await call({ op: "screenshot" });
  await call({ op: "preview_background_notice" });
  const observed = await call({ op: "inspect", limit: 1 });
  assert.equal(observed.notifications, 1);
  await call({ op: "pause", ms: 550 });
  const notice = await call({ op: "screenshot" });

  await call({ op: "preview_server_launch_choice" });
  await wait(id("keep-ui-for-managed-server"));
  await call({ op: "pause", ms: 550 });
  const serverChoice = await call({ op: "screenshot" });
  await click(id("keep-ui-for-managed-server"));
  assert.deepEqual(await call({ op: "server_launch_choice_result" }), { choice: "keep_open" });
  await waitClosed();
  await call({ op: "preview_server_launch_choice" });
  await wait(id("use-configured-launch-policy"));
  // A newly mounted button still moves during the dialog entrance.
  await call({op:"pause",ms:350});
  await click(id("use-configured-launch-policy"));
  assert.deepEqual(await call({ op: "server_launch_choice_result" }), { choice: "restore_after_game" });
  await waitClosed();
  await call({ op: "preview_server_launch_choice" });
  await wait(id("cancel-managed-game-launch"));
  // A newly mounted button still moves during the dialog entrance.
  await call({op:"pause",ms:350});
  await click(id("cancel-managed-game-launch"));
  await waitClosed();
  assert.deepEqual(await call({ op: "server_launch_choice_result" }), { choice: null });
  await writeFile(join(root, "captures.json"), JSON.stringify({ settings, notice, serverChoice }, null, 2));
  console.log(JSON.stringify({ settings, notice, serverChoice }));
} finally {
  await session.close();
}
