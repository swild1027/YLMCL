import {casePage,recordFailure} from "./caseTrace.mjs";
// Exercise the hand-off independently of OS cursor motion or the current monitor DPI.
import assert from "node:assert/strict";
import { createRequire } from "node:module";
const { chromium } = createRequire(import.meta.url)(
  process.env.PLAYWRIGHT_MODULE || "playwright",
);
const browser = await chromium.launch({
  executablePath: process.env.BROWSER_EXECUTABLE,
});
try {
  const page = await casePage(browser, {
    viewport: { width: 1000, height: 720 },
    deviceScaleFactor: 2,
  });
  const url = new URL(
    "/pointer-fixture",
    process.env.FRONTEND_URL || "http://127.0.0.1:1420",
  );
  await page.route(url.href, (r) =>
    r.fulfill({
      contentType: "text/html",
      body: "<!doctype html><body>Pointer fixture",
    }),
  );
  await page.goto(url.href);
  await page.bringToFront();
  await page.evaluate(async () => {
    const { followInventoryPointer } =
      await import("/src/lib/vanilla26/followPointer.ts");
    window.draws = [];
    window.requests = [];
    window.__TAURI_INTERNALS__ = {
      invoke: (_command, args) =>
        new Promise((resolve, reject) =>
          window.requests.push({ resolve, reject, previous: args?.previous }),
        ),
    };
    window.stopTracking = followInventoryPointer((p) => window.draws.push(p));
  });
  const pending = () =>
    page.waitForFunction(() => window.requests.length === 1, null, {
      timeout: 2200,
      polling: 10,
    });
  const reply = (p) =>
    page.evaluate((point) => window.requests.shift().resolve(point), p);
  const last = () => page.evaluate(() => window.draws.at(-1));
  const signal = (type) =>
    page.evaluate((t) => window.dispatchEvent(new Event(t)), type);
  const leave = () =>
    page.evaluate(() =>
      window.dispatchEvent(
        new PointerEvent("pointerout", { pointerType: "mouse" }),
      ),
    );
  await pending();
  await reply([400, 100]);
  await page.mouse.move(150, 80);
  await leave();
  await pending();
  // Win32 can still report the last in-bounds pixel when WebView2 has sent its leave.
  await reply([1998, 100]);
  await pending();
  await reply([-240, 100]);
  await pending();
  assert.deepEqual(await last(), { x: -120, y: 50 });
  assert.deepEqual(
    await page.evaluate(() => window.requests[0].previous),
    [-240, 100],
  );
  // No duplicate requests or late repaint during rapid boundary crossings.
  await page.mouse.move(120, 70);
  await leave();
  await leave();
  assert.equal(await page.evaluate(() => window.requests.length), 1);
  await reply([-999, 999]);
  await pending();
  assert.deepEqual(await last(), { x: 120, y: 70 });
  await page.mouse.move(130, 75);
  await reply([-600, 400]);
  await page.waitForTimeout(100);
  assert.deepEqual(await last(), { x: 130, y: 75 });
  assert.equal(await page.evaluate(() => window.requests.length), 0);
  await leave();
  await pending();
  await reply([2200, 100]);
  await pending();
  await page.evaluate(() =>
    window.requests.shift().reject(Error("transient IPC failure")),
  );
  await pending();
  assert.deepEqual(await last(), { x: 1100, y: 50 });
  await reply(null);
  await page.waitForTimeout(320);
  assert.equal(await last(), null);
  assert.equal(
    await page.evaluate(() => window.requests.length),
    0,
    "native background denial parks tracking even without DOM blur",
  );
  await signal("focus");
  await pending();
  await reply([2300, 400]);
  await pending();
  assert.deepEqual(await last(), { x: 1150, y: 200 });
  await signal("blur");
  await reply([-400, -200]);
  await page.waitForTimeout(320);
  assert.equal(await last(), null);
  assert.equal(await page.evaluate(() => window.requests.length), 0);
  await signal("focus");
  await pending();
  await reply([2350, 400]);
  await pending();
  await page.setViewportSize({ width: 500, height: 720 });
  await page.waitForFunction(() => window.draws.at(-1) === null);
  await reply([2350, 400]);
  await page.waitForTimeout(200);
  assert.equal(
    await page.evaluate(() => window.requests.length),
    0,
    "compact sidebar stops native sampling",
  );
  await page.setViewportSize({ width: 1000, height: 720 });
  await pending();
  await page.evaluate(() => window.stopTracking());
  await reply([2200, 300]);
  await page.waitForTimeout(150);
  assert.equal(await page.evaluate(() => window.requests.length), 0);
  assert.equal(await last(), null);
  // Advance the display clock explicitly: a moving cursor should request its
  // next position on each frame, not after a wall-clock sleep after every reply.
  const cadence = await page.evaluate(async () => {
    const { followInventoryPointer } =
      await import("/src/lib/vanilla26/followPointer.ts");
    const originalFrame = window.requestAnimationFrame;
    const originalCancel = window.cancelAnimationFrame;
    const frames = new Map();
    let nextId = 0;
    window.requestAnimationFrame = (callback) => {
      frames.set(++nextId, callback);
      return nextId;
    };
    window.cancelAnimationFrame = (id) => frames.delete(id);
    const stop = followInventoryPointer(() => {});
    let ticks = 0;
    try {
      for (; ticks < 10; ticks++) {
        if (window.requests.length !== 1) break;
        window.requests.shift().resolve([-100 - ticks, 80]);
        await new Promise((resolve) => setTimeout(resolve, 0));
        if (frames.size !== 1) break;
        const [id, callback] = frames.entries().next().value;
        frames.delete(id);
        callback((ticks * 1000) / 120);
      }
      return ticks;
    } finally {
      stop();
      for (const request of window.requests.splice(0)) request.resolve(null);
      window.requestAnimationFrame = originalFrame;
      window.cancelAnimationFrame = originalCancel;
    }
  });
  assert.equal(
    cadence,
    10,
    "continuous movement must not incur a fixed post-reply sleep",
  );
  console.log(
    "PASS border race, signed/DPI coordinates, stale replies, one in-flight read, transient failure, focus loss and disposal",
  );
} catch (error) {
  await recordFailure(browser);
  throw error;
} finally {
  await browser.close();
}
