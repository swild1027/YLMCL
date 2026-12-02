// Real WebView2/Win32 coordinates are checked separately in the desktop window.
// This deterministic boundary check exercises DPI, late replies, and cancellation.
import assert from "node:assert/strict";
import { createRequire } from "node:module";
const { chromium } = createRequire(import.meta.url)(
  process.env.PLAYWRIGHT_MODULE || "playwright",
);
const browser = await chromium.launch({
  executablePath: process.env.BROWSER_EXECUTABLE,
});
try {
  const page = await browser.newPage({
    viewport: { width: 1000, height: 720 },
    deviceScaleFactor: 2,
  });
  const url = new URL(
    "/pointer-fixture",
    process.env.FRONTEND_URL || "http://127.0.0.1:1420",
  );
  await page.route(url.href, (route) =>
    route.fulfill({
      contentType: "text/html",
      body: "<!doctype html><body>Pointer fixture</body>",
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
      invoke: () => new Promise((resolve) => window.requests.push(resolve)),
    };
    window.stopTracking = followInventoryPointer((point) =>
      window.draws.push(point),
    );
  });
  const resolve = (point) =>
    page.evaluate((p) => window.requests.shift()(p), point);
  const last = () => page.evaluate(() => window.draws.at(-1));
  const pending = () =>
    page.waitForFunction(() => window.requests.length === 1);
  await pending();
  await resolve([-240, 100]);
  await pending();
  assert.deepEqual(await last(), { x: -120, y: 50 });
  // A queued desktop sample must not overwrite a later in-window movement.
  await page.mouse.move(150, 80);
  await resolve([-600, 400]);
  await page.waitForTimeout(110);
  assert.deepEqual(await last(), { x: 150, y: 80 });
  assert.equal(await page.evaluate(() => window.requests.length), 0);
  const leave = () =>
    page.evaluate(() =>
      window.dispatchEvent(
        new PointerEvent("pointerout", { pointerType: "mouse" }),
      ),
    );
  await leave();
  await pending();
  await page.evaluate(() => window.dispatchEvent(new Event("blur")));
  await resolve([2200, 300]);
  await page.waitForTimeout(110);
  assert.equal(await last(), null);
  assert.equal(await page.evaluate(() => window.requests.length), 0);
  await leave();
  await pending();
  await resolve(null);
  await page.waitForTimeout(110);
  assert.equal(await page.evaluate(() => window.requests.length), 0);
  await page.evaluate(() => window.stopTracking());
  console.log(
    "PASS desktop gaze: signed DPI coordinates, local re-entry, stale reply and foreground loss",
  );
} finally {
  await browser.close();
}
