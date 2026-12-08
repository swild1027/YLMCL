// Exercise the real GPUI catalogue and its lazily owned controls using only
// replay fixture metadata. Do not confirm installation or contact a provider.
import assert from "node:assert/strict";
import { mkdir, writeFile } from "node:fs/promises";
import { resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { startReplay } from "./agent-client.mjs";

const [binary, output, ...extra] = process.argv.slice(2);
if (!binary || !output || extra.length) {
  console.error("Usage: node scripts/gpui/agent-resource-lifecycle.mjs <ui-replay exe> <new output directory>");
  process.exit(2);
}
const root = resolve(output);
await mkdir(root);
process.env.APPDATA = resolve(root, "appdata");
await mkdir(process.env.APPDATA);
delete process.env.YLMCL_CURSEFORGE_API_KEY;

const session = await startReplay({ binary, profile: "player", output: resolve(root, "player") });
const id = (id) => ({ by: "id", id });
const name = (name, role = "Button") => ({ by: "label", name, role });
const call = async (op) => {
  const reply = await session.send(op);
  assert.equal(reply.ok, true, JSON.stringify(reply));
  return reply.result;
};
const wait = (target) => call({ op: "wait_for", target, timeout_ms: 5000 });
const click = (target) => call({ op: "click", target });
const settleDialog = () => delay(300); // GPUI entrance/exit is up to 250 ms.

try {
  await call({ op: "resize", width: 1280, height: 820 });
  const entry = name("探索模组");
  const search = id("search-resources");
  await wait(entry);
  await click(entry);
  await wait(search);
  await click(id("player"));
  await wait(id("home-hero-art"));
  await click(id("nav-back"));
  await wait(search);
  await click(name("搜索模组", "TextInput"));
  await call({ op: "type", text: "memoryprobe" });
  await click(search);

  const project = name("查看项目：Replay Memory Probe");
  const file = id("file:memoryfile");
  const cancel = id("cancel-file");
  const confirm = id("confirm-file");
  const shots = [];
  for (let visit = 0; visit < 2; ++visit) {
    await wait(project);
    await click(project);
    await wait(file);
    await click(file);
    await call({ op: "wait_for", target: confirm, state: "disabled", timeout_ms: 5000 });
    await settleDialog();
    shots.push(await call({ op: "screenshot" }));
    await click(cancel);
    // The buttons disappear before the modal's GPUI exit transition finishes.
    // Reopen after that animation, not during the outgoing dialog's last frame.
    await settleDialog();
    await call({ op: "wait_for", target: confirm, absent: true, timeout_ms: 5000 });
    await wait(file);
    await click(name("返回资源目录"));
  }
  await wait(project);
  await click(id("player"));
  await wait(id("home-hero-art"));
  await click(id("nav-back"));
  await wait(project);
  shots.push(await call({ op: "screenshot" }));
  await writeFile(resolve(root, "resource-lifecycle.json"), JSON.stringify({ passed: true, shots }, null, 2));
} finally {
  await session.close();
}
