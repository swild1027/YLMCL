// Deterministic: Modrinth is loopback and the GTNH search adapter is local.
// No downloads or real profile changes.
import assert from "node:assert/strict";
import { startReplay } from "./agent-client.mjs";

const [binary, output] = process.argv.slice(2);
assert.ok(binary && output, "Usage: federated-catalog-replay.mjs <ui-replay exe> <new output>");
process.env.YLMCL_CURSEFORGE_API_KEY = "";
const session = await startReplay({ binary, profile: "player", output });
const id = (id) => ({ by: "id", id });
const label = (name) => ({ by: "label", name });
const call = async (action) => {
  const response = await session.send(action);
  assert.equal(response.ok, true, JSON.stringify(response));
  return response.result;
};
const click = (target) => call({ op: "click", target });
const inspect = async () => (await call({ op: "inspect", query: "查看项目：回放项目", limit: 1 })).catalog;
const wait = (target, absent = false) => call({ op: "wait_for", target, absent, timeout_ms: 4000 });

try {
  await call({ op: "resize", width: 1000, height: 730 });
  await click(id("game-catalog"));
  await click(label("整合包"));
  await click(id("catalog-source:all"));
  assert.deepEqual((await inspect()).sources, []);
  await click(id("catalog-source:modrinth-v2"));
  assert.deepEqual((await inspect()).sources, ["modrinth-v2"]);
  await wait(id("modrinth-v2:feed-000"));
  const native = (await inspect()).results;
  assert.deepEqual(native.slice(0, 3).map((row) => row[1]), ["feed-000", "feed-001", "feed-002"]);
  await click(id("catalog-source:gtnh"));
  await wait(id("gtnh:gt-new-horizons"));
  const subset = await inspect();
  assert.deepEqual(subset.sources, ["modrinth-v2", "gtnh"]);
  assert.deepEqual([...new Set(subset.results.map((row) => row[0]))].sort(), ["gtnh", "modrinth-v2"]);
  const screenshot = await call({ op: "screenshot" });
  await click(label("搜索整合包"));
  await call({ op: "type", text: "catalog-cancel-fixture" });
  await click(id("search-resources"));
  await wait(id("cancel-catalog-search"));
  await click(id("cancel-catalog-search"));
  await call({ op: "pause", ms: 1050 });
  const stopped = await inspect();
  assert.equal(stopped.cancelled, true);
  assert.deepEqual(stopped.results, []);
  assert.deepEqual(stopped.sources, subset.sources);
  await click(id("game-catalog"));
  await click(label("模组"));
  await wait(id("catalog-source:gtnh"), true);
  await click(id("game-catalog"));
  await click(label("整合包"));
  assert.deepEqual((await inspect()).sources, subset.sources, "profile preference survives reopening the category");
  console.log(JSON.stringify({ subset: subset.sources, nativeOrder: native.slice(0, 3), cancelled: true, screenshot }));
} finally {
  await session.close();
}
