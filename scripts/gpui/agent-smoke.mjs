// Exercise the generic protocol against real production GPUI views. No Rust
// scenario knows these steps. Use a development binary built with ui-replay.
import assert from "node:assert/strict";
import { access, mkdir } from "node:fs/promises";
import { resolve } from "node:path";
import { startReplay } from "./agent-client.mjs";

const [binary, root, ...extra] = process.argv.slice(2);
if (!binary || !root || extra.length) {
  console.error("Usage: node scripts/gpui/agent-smoke.mjs <development exe> <new output directory>");
  process.exit(2);
}
await mkdir(root);
const id = (id) => ({ by: "id", id });
const label = (name, role) => ({ by: "label", name, role });

async function exercise(profile, test) {
  const session = await startReplay({ binary, profile, output: resolve(root, profile) });
  const call = async (action) => {
    const response = await session.send(action);
    assert.equal(response.ok, true, JSON.stringify(response));
    return response.result;
  };
  try {
    await test(call, session);
  } finally {
    await session.close();
  }
}

await exercise("player", async (call, session) => {
  await call({ op: "wait_for", target: label("岛屿建筑 · 回放样本", "Button"), timeout_ms: 4000 });
  const capabilities = await call({ op: "describe" });
  assert.equal(capabilities.protocol, 1);
  assert.ok(capabilities.actions.some(({ op }) => op === "sample_motion"));
  const compact = await call({ op: "inspect", query:"下载", limit: 1 });
  assert.equal(compact.elements.length, 1);
  assert.ok(compact.matching > 1 && compact.truncated);
  await call({ op: "wait_for", target:id("nav-back"), state:"disabled", timeout_ms:200 });
  let home = await call({op:"inspect"});
  assert.equal(home.page, "home");
  assert.equal(home.active, false);
  if(home.elements.some(e=>e.id==="toggle-shelf-filter")) {
    await call({op:"click",target:id("toggle-shelf-filter")});
    home=await call({op:"inspect"});
  }
  const search=home.elements.find(e=>e.label==="查找实例"&&e.role==="TextInput");
  assert.ok(search,"home find opens the actual search field");
  await call({ op: "click", target: { by: "path", path: search.path } });
  await call({ op: "type", text: "林间" });
  await call({ op: "wait_for", target: label("岛屿建筑 · 回放样本", "Button"), absent: true, timeout_ms: 4000 });
  const filtered = await call({ op: "inspect" });
  assert.ok(filtered.elements.some((e) => e.label === "林间生存 · 回放样本"));
  assert.ok(!filtered.elements.some((e) => e.label === "岛屿建筑 · 回放样本"));

  const missing = await session.send({ op: "click", target: id("not-an-element") });
  assert.equal(missing.ok, false);
  assert.match(missing.error, /No matching visible control/);
  const catalogLink = label("下载中心", "Button");
  await call({ op: "resize", width: 980, height: 680 });
  await call({ op: "move", target: catalogLink });
  await call({ op: "down" });
  assert.equal((await call({ op: "inspect" })).page, "home");
  await call({ op: "up" });
  await call({ op: "wait_for", target: id("latest:1.21.1"), timeout_ms: 4000 });
  const narrow = await call({ op: "screenshot" });
  await access(narrow.path);

  await call({ op: "click", target: label("开始游戏", "Button") });
  await call({ op: "resize", width: 1280, height: 820 });
  await call({ op: "click", target: catalogLink });
  await call({ op: "wait_for", target: id("latest:1.21.1"), timeout_ms: 4000 });
  const wide = await call({ op: "screenshot" });
  await access(wide.path);
  assert.ok(wide.width > narrow.width && wide.height > narrow.height);
  assert.equal((await call({ op: "inspect" })).active, false);
  console.log("GPUI player: discovery, search filtering, missing target, down/up, two live viewport sizes");
});

await exercise("operator", async (call) => {
  const state = await call({ op: "inspect" });
  assert.equal(state.page, "operator");
  const trigger = state.elements.find((e) => e.label === "服主套件" && e.role === "Button");
  assert.ok(trigger);
  const motion = await call({
    op: "sample_motion",
    trigger: { op: "click", target: { by: "path", path: trigger.path } },
    reset: { op: "press", key: "escape" },
    times_ms: [10, 35, 60, 85, 110, 150, 200],
  });
  assert.equal(motion.method, "independent_retakes");
  assert.equal(motion.frames.length, 7);
  for (const frame of motion.frames) await access(frame.path);
  assert.ok(motion.frames[0].timing.actual_ms < 90);
  await call({ op: "press", key: "escape" });
  await call({ op: "wait_for", target: id("activate-suite"), absent: true, timeout_ms: 1000 });
  console.log("GPUI operator: current-frame target, seven arbitrary time checkpoints, cancel");
});
