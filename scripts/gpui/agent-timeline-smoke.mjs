// Real launcher acceptance for same-run gestures. Run with the ui-replay
// debug build; each profile gets a separate disposable hidden window.
import { startReplay } from "./agent-client.mjs";
import assert from "node:assert/strict";
import { mkdir } from "node:fs/promises";
import { resolve } from "node:path";

const [binary, root, ...extra] = process.argv.slice(2);
if (!binary || !root || extra.length) {
  console.error("Usage: node scripts/gpui/agent-timeline-smoke.mjs <development exe> <new output directory>");
  process.exit(2);
}
await mkdir(root);
const id = (id) => ({ by: "id", id });
const at = (at_ms, op, args = {}) => ({ at_ms, event: { op, ...args } });
async function run(profile, work) {
  const session = await startReplay({ binary, profile, output: resolve(root, profile) });
  const call = async (action) => {
    const response = await session.send(action);
    assert.equal(response.ok, true, JSON.stringify(response));
    return response.result;
  };
  try {
    await work(call, session);
  } finally {
    await session.close();
  }
}

await run("player", async (call) => {
  await call({ op: "resize", width: 980, height: 680 });
  await call({ op: "wait_for", target: id("extensions"), timeout_ms: 3000 });
  const screen = await call({ op: "inspect", query: "extensions", limit: 4 });
  const trigger = screen.elements.find((el) => el.id === "extensions").bounds;
  const tooltip = { by: "point", x: (trigger.x + trigger.width / 2) / screen.viewport.width,
    y: (trigger.y + trigger.height + 26) / screen.viewport.height };
  const empty = { by: "point", x: 0.47, y: 0.78 };
  const result = await call({ op: "timeline", lateness_ms: 30, events: [
    at(0, "move", { target: empty }), at(16, "paint", { target: tooltip }),
    at(25, "move", { target: id("instance-library") }), at(63, "move", { target: id("game-tools") }),
    at(100, "move", { target: id("extensions") }), at(245, "paint", { target: tooltip }),
    at(260, "move", { target: empty }), at(640, "paint", { target: tooltip }),
    at(700, "move", { target: id("extensions") }), at(1050, "paint", { target: tooltip }),
    at(1350, "paint", { target: tooltip }), at(1400, "move", { target: empty }),
    at(1900, "paint", { target: tooltip }),
  ] });
  assert.equal(result.passed, true, JSON.stringify(result));
  const [before, shortHover, abandoned, beforeDelay, longHover, left] = result.events
    .filter((e) => e.op === "paint").map((e) => e.result.background_quads);
  assert.deepEqual(shortHover, before, "short hover did not open a tooltip");
  assert.deepEqual(abandoned, before, "leaving cancelled the first tooltip");
  assert.deepEqual(beforeDelay, before, "new hover did not inherit the old timer");
  assert.notDeepEqual(longHover, before, "sustained hover painted the tooltip region");
  assert.deepEqual(left, before, "leaving restored the tooltip region");
  const final = await call({ op: "inspect", limit: 1 });
  assert.equal(final.page, "home");
  assert.equal(final.active, false);
  assert.equal(final.pressed, false);
  console.log(JSON.stringify({ profile: "player", elapsedMs: result.total_ms, maxLateMs: result.max_lateness_ms,
    finding: "tooltip delayed, cancelled on departure, shown on a new sustained hover, then cleared; no click" }));
});

await run("operator", async (call, session) => {
  const bad = await session.send({ op: "timeline", events: [at(0, "move", { target: id("suite-package") }), at(10, "down")] });
  assert.equal(bad.ok, false);
  await call({ op: "wait_for", target: id("activate-suite"), absent: true, timeout_ms: 0 });
  const result = await call({ op: "timeline", lateness_ms: 30, events: [
    at(0, "move", { target: id("suite-package") }), at(12, "down"), at(32, "up"),
    at(55, "expect", { target: id("activate-suite"), state: "visible" }),
    at(100, "press", { key: "escape" }),
    at(133, "expect", { target: id("activate-suite"), state: "absent" }),
    at(147, "down"), at(160, "up"),
    at(200, "expect", { target: id("activate-suite"), state: "visible" }),
    at(225, "press", { key: "escape" }),
    at(260, "expect", { target: id("activate-suite"), state: "absent" }),
  ] });
  assert.equal(result.passed, true, JSON.stringify(result));
  const release = result.events.find((e) => e.op === "up");
  const escape = result.events.find((e) => e.op === "press");
  const interruptionMs = escape.actual_ms - release.actual_ms;
  assert.ok(interruptionMs > 0 && interruptionMs < 120, "Esc was delivered during the 150 ms entrance");
  console.log(JSON.stringify({ profile: "operator", elapsedMs: result.total_ms, maxLateMs: result.max_lateness_ms,
    interruptionMs, finding: "opened, cancelled in-flight, re-opened and closed in the same gesture" }));
});
