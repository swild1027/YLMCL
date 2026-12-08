// Opt-in GTNH metadata replay. Does not start the real public archive transfer or run Minecraft.
import assert from "node:assert/strict";
import { startReplay } from "./agent-client.mjs";

const [binary, output, ...extra] = process.argv.slice(2);
if (!binary || !output || extra.length) {
  console.error("Usage: node scripts/gpui/provider-catalog-replay.mjs <ui-replay exe> <new output directory>");
  process.exit(2);
}
process.env.YLMCL_CURSEFORGE_API_KEY = "";
const session = await startReplay({ binary, profile: "player", output });
const id = (id) => ({ by: "id", id });
const call = async (action) => {
  const result = await session.send(action);
  assert.equal(result.ok, true, JSON.stringify(result));
  return result.result;
};
const click = (target) => call({ op: "click", target });
const visible = (target) => call({ op: "wait_for", target, timeout_ms: 5000 });
try {
  await call({ op: "resize", width: 1120, height: 760 });
  await click(id("game-catalog"));
  await click({ by: "label", name: "整合包" });
  await click(id("catalog-source:all"));
  await click(id("catalog-source:gtnh"));
  await visible(id("gtnh:gt-new-horizons"));
  await click(id("gtnh:gt-new-horizons"));
  await visible(id("provider-project-wiki"));
  let file;
  for (let i = 0; i < 12 && !file; i++) {
    const result = await call({ op: "inspect", query: "provider-install:", limit: 24 });
    file = result.elements.find((el) => el.role === "Button" && el.id?.startsWith("provider-install:"));
    if (!file) await call({ op: "pause", ms: 750 });
  }
  assert.ok(file, "GTNH has no visible installation button");
  assert.ok(file.id.includes("downloads.gtnewhorizons.com/Multi_mc_downloads/"));
  assert.equal(file.label, "下载安装");
  const screenshot = await call({ op: "screenshot" });
  console.log(JSON.stringify({ gtnh: file.id, action: file.label, wiki: true, screenshot }));
} finally {
  await session.close();
}
