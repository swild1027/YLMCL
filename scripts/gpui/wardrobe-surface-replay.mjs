// Integration fixture for the default Windows D3D11 wardrobe path.
// Geometry, controls and screenshots come from the actual GPUI window.
import assert from "node:assert/strict";
import { mkdir, writeFile } from "node:fs/promises";
import { resolve, join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { startReplay } from "./agent-client.mjs";

const [binary, output, ...extra] = process.argv.slice(2);
if (!binary || !output || extra.length) {
  console.error("Usage: node scripts/gpui/wardrobe-surface-replay.mjs <ui-replay exe> <fresh output>");
  process.exit(2);
}
const root = resolve(output);
await mkdir(root);
const id = (value) => ({ by: "id", id: value });
const records = [];
for (const mode of ["legacy", "native", "fallback"]) {
  const appData = join(root, mode + "-appdata");
  await mkdir(appData);
  process.env.APPDATA = appData;
  delete process.env.YLMCL_WARDROBE_BACKEND;
  delete process.env.YLMCL_WARDROBE_FORCE_NATIVE_FAILURE;
  if (mode === "legacy") process.env.YLMCL_WARDROBE_BACKEND = "legacy";
  if (mode === "fallback") process.env.YLMCL_WARDROBE_FORCE_NATIVE_FAILURE = "1";

  let trace = "";
  const dir = join(root, mode);
  const session = await startReplay({
    binary,
    profile: "player",
    output: dir,
    onStderr: (bytes) => { trace += bytes; },
  });
  const call = async (action) => {
    const reply = await session.send(action);
    assert(reply.ok, JSON.stringify(reply));
    return reply.result;
  };
  const wait = (name, absent = false) =>
    call({ op: "wait_for", target: id(name), absent, timeout_ms: 5000 });
  const click = (name) => call({ op: "click", target: id(name) });
  const size = (width, height) => call({ op: "resize", width, height });
  const shot = async (phase) => {
    records.push({ mode, phase, ...(await call({ op: "screenshot" })) });
  };
  const open = async () => {
    await click("open-wardrobe");
    await wait("wardrobe-to-accounts");
    // A hidden replay starts platform GPU work when explicitly rendering a
    // frame. Kick it even in the injected-failure case, without another click.
    await call({ op: "screenshot" });
    await delay(2100);
  };
  try {
    await size(1280, 820);
    await wait("home-hero-art");
    await open();
    await shot("open-no-more-input");
    await click("rotate-right");
    await delay(650);
    await shot("rotate");
    await click("wear-layers");
    await delay(650);
    await shot("base-layer");
    await click("wear-layers");
    await delay(650);
    await shot("layers-restored");
    await size(1500, 950);
    await delay(850);
    await shot("grow");
    await size(960, 680);
    await delay(850);
    await shot("shrink");
    await size(1280, 820);
    await delay(850);
    await shot("restore-size");
    await call({ op: "press", key: "escape" });
    await wait("wardrobe-to-accounts", true);
    await open();
    await shot("reopen");
    await call({ op: "press", key: "escape" });
    await wait("wardrobe-to-accounts", true);
    if (mode === "native") {
      assert.match(trace, /wardrobe-native,compositor-device-reused/);
      assert.doesNotMatch(trace, /wardrobe-native,render-error/);
    } else if (mode === "fallback") {
      assert.match(trace, /injected native portrait failure/);
      assert.doesNotMatch(trace, /wardrobe-native,compositor-device-reused/);
    }
  } finally {
    await session.close();
    await writeFile(join(dir, "driver.log"), trace, "utf8");
  }
}
await writeFile(join(root, "captures.json"), JSON.stringify(records, null, 2));
console.log(records.length + " captures: legacy, shared D3D11 device and forced native initialization failure");
