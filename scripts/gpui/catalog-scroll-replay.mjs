// Continuous wheel input against the loopback catalog; never a public provider.
import assert from "node:assert/strict";
import { startReplay } from "./agent-client.mjs";

const [binary, output, size, ...extra] = process.argv.slice(2);
if (!binary || !output || (size && size !== "compact") || extra.length) {
  console.error("Usage: node scripts/gpui/catalog-scroll-replay.mjs <ui-replay exe> <new output directory> [compact]");
  process.exit(2);
}
// Empty is deliberately rejected before the app can use a stored provider key.
process.env.YLMCL_CURSEFORGE_API_KEY = "";
const session = await startReplay({ binary, profile: "player", output });
const id = (value) => ({ by: "id", id: value });
const label = (name) => ({ by: "label", name, role: "Button" });
const op = async (action) => {
  const response = await session.send(action);
  assert.equal(response.ok, true, JSON.stringify(response));
  return response.result;
};
const rows = async () => {
  const screen = await op({ op: "inspect", query: "查看项目：回放项目 feed-", limit: 24 });
  screen.rows = screen.elements.filter((el) => el.label?.startsWith("查看项目："))
    .sort((a, b) => a.bounds.y - b.bounds.y);
  return screen;
};
const rowIndex = (row) => Number(row.label.slice(-3));
const point = (screen, row) => ({
  by: "point",
  x: (row.bounds.x + row.bounds.width * 0.4) / screen.viewport.width,
  y: (row.bounds.y + row.bounds.height * 0.5) / screen.viewport.height,
});
try {
  const compact = size === "compact";
  await op({ op: "resize", width: compact ? 980 : 1120, height: compact ? 680 : 760 });
  await op({ op: "click", target: id("game-catalog") });
  await op({ op: "click", target: label("模组") });
  await op({ op: "wait_for", target: label("查看项目：回放项目 feed-000"), timeout_ms: 3000 });
  const first = await rows();
  assert.equal(first.page, "resources");
  assert.ok(first.rows.length > 0);
  assert.ok(first.catalog.lifecycle.visible_rows > 0);
  const parked = await op({op: "preview_catalogue_park"});
  assert.equal(parked.lifecycle.visible_rows, 0);
  await op({op:"wait_for",target:label("查看项目：回放项目 feed-000"),timeout_ms:3000});
  const resumed = await rows();
  assert.ok(resumed.catalog.lifecycle.visible_rows > 0);
  assert.equal(resumed.catalog.lifecycle.generation, first.catalog.lifecycle.generation);
  assert.equal(resumed.catalog.lifecycle.pages_started, first.catalog.lifecycle.pages_started);
  // Optional long visit with the background already retired. The
  // catalogue can still accumulate unpinned artwork without navigation.
  if (process.env.YLMCL_VERIFY_IDLE_BROWSE === "1") {
    const resources = async () => (await op({op:"inspect", query:"resource-lifecycle"})).resources;
    await op({op:"preview_memory_pressure"});
    const initial = await resources();
    assert.equal(initial.valley, false);
    for (const ms of [5000, 5000, 500]) await op({op:"pause", ms});
    const stable = await resources();
    assert.ok(stable.capacity_reads > initial.capacity_reads);
    assert.equal(stable.mode, initial.mode);
    assert.equal((await rows()).catalog.lifecycle.pages_started, first.catalog.lifecycle.pages_started);
  }
  const events = [{ at_ms: 0, event: { op: "move", target: point(first, first.rows[0]) } }];
  for (let i = 1; i <= 44; i++) {
    events.push({ at_ms: i * 45, event: { op: "scroll", dx: 0, dy: -66 } });
  }
  const timeline = await op({ op: "timeline", lateness_ms: 60, events });
  assert.equal(timeline.passed, true, JSON.stringify(timeline));
  const after = await rows();
  assert.ok(after.rows.length > 0, "a real result must remain visible");
  assert.ok(rowIndex(after.rows.at(-1)) >= 26, JSON.stringify(after.rows));
  const samples = after.catalog.samples.slice(first.catalog.samples.length);
  const beforeEnd = samples.filter((sample) => sample.rows > 0 && sample.rows < 97);
  assert.ok(!beforeEnd.some((sample) => sample.remaining <= 1),
    "the viewport reached an unfinished page boundary");
  const servedCounts = new Set(samples.map((sample) => sample.rows));
  assert.ok(servedCounts.size >= 3, "the wheel run did not cross two append boundaries");
  assert.ok(after.rows.length <= 11, "far rows must not be instantiated");
  const anchor = after.rows[Math.floor(after.rows.length / 2)];
  await op({ op: "click", target: label(anchor.label) });
  await op({ op: "wait_for", target: id("resource-back"), timeout_ms: 1000 });
  await op({ op: "click", target: id("resource-back") });
  await op({ op: "pause", ms: 60 });
  const restored = await rows();
  const returned = restored.rows.find((el) => el.label === anchor.label);
  assert.ok(returned, "return must restore the same entry");
  assert.ok(Math.abs(returned.bounds.y - anchor.bounds.y) <= 1, "return moved the row");
  assert.equal(restored.catalog.restored_focus, true, "return did not restore the row's focus");
  await op({ op: "press", key: "pagedown" });
  const viaKey = await rows();
  assert.ok(rowIndex(viaKey.rows[0]) > rowIndex(restored.rows[0]), "Page Down did not advance");
  await op({ op: "press", key: "pageup" });
  const up = await rows();
  assert.ok(rowIndex(up.rows[0]) < rowIndex(viaKey.rows[0]), "Page Up did not advance backwards");
  const screenshot = await op({ op: "screenshot" });
  console.log(JSON.stringify({
    viewport: first.viewport,
    scrollEvents: events.length - 1,
    totalMs: timeline.total_ms,
    firstVisible: rowIndex(after.rows[0]),
    lastVisible: rowIndex(after.rows.at(-1)),
    visibleRows: after.rows.length,
    appendBoundaries: servedCounts.size - 1,
    stalledAtBoundary: 0,
    anchorDisplacement: returned.bounds.y - anchor.bounds.y,
    screenshot,
  }));
} finally {
  await session.close();
}
