import assert from "node:assert/strict";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const { chromium } = require(process.env.PLAYWRIGHT_MODULE || "playwright");
const browser = await chromium.launch({
  executablePath: process.env.BROWSER_EXECUTABLE,
  args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader"],
});
try {
  const page = await browser.newPage({
    viewport: { width: 1280, height: 820 },
  });
  await page.goto(process.env.FRONTEND_URL || "http://127.0.0.1:1420");
  const canvas = page.locator(".sidebar-bottom canvas");
  const frames = () =>
    page.evaluate(
      () =>
        new Promise((done) =>
          requestAnimationFrame(() => requestAnimationFrame(done)),
        ),
    );
  async function pose(right) {
    const box = await canvas.boundingBox();
    await page.mouse.move(
      right ? box.x + box.width + 200 : 2,
      box.y + box.height / 2,
    );
    await frames();
    return page.screenshot({
      clip: {
        x: Math.round(box.x + box.width / 2 - 37),
        y: Math.round(box.y + 7),
        width: 74,
        height: Math.floor(box.height - 14),
      },
    });
  }
  // Crop inside the canvas so a hovered button outline cannot pass this test.
  async function checkTurning() {
    await pose(true);
    const left = await pose(false);
    const right = await pose(true);
    assert.ok(
      !left.equals(right),
      "moving the mouse must change the rendered model",
    );
    assert.ok(
      left.equals(await pose(false)),
      "returning the mouse restores the pose",
    );
  }
  await canvas.waitFor();
  await checkTurning();
  await page.emulateMedia({ reducedMotion: "reduce" });
  await checkTurning();
  await page.evaluate(() =>
    localStorage.setItem(
      "ylmcl:appearance",
      JSON.stringify({ reduceMotion: true }),
    ),
  );
  await page.reload();
  await canvas.waitFor();
  await checkTurning();
  await page.locator(".player-model__open").click();
  await page.getByRole("dialog").waitFor();
  assert.ok(
    (await pose(false)).equals(await pose(true)),
    "modal pauses the background player",
  );
  await page.getByRole("button", { name: "关闭对话框" }).click();
  await checkTurning();
  const idleDraws = await canvas.evaluate(async (element) => {
    const gl = element.getContext("webgl2");
    const draw = gl.drawArrays;
    let calls = 0;
    gl.drawArrays = function (...args) {
      calls++;
      return draw.apply(this, args);
    };
    try {
      for (let i = 0; i < 12; i++) await new Promise(requestAnimationFrame);
      return calls;
    } finally {
      delete gl.drawArrays;
    }
  });
  assert.equal(
    idleDraws,
    0,
    "the stationary sidebar model must not keep drawing",
  );

  await canvas.evaluate(
    (element) =>
      new Promise((resolve, reject) => {
        const extension = element
          .getContext("webgl2")
          .getExtension("WEBGL_lose_context");
        if (!extension)
          throw new Error("test WebGL context-loss extension unavailable");
        const timer = setTimeout(
          () => reject(new Error("WebGL context did not recover")),
          5000,
        );
        element.addEventListener(
          "webglcontextlost",
          () => setTimeout(() => extension.restoreContext(), 0),
          { once: true },
        );
        element.addEventListener(
          "webglcontextrestored",
          () => {
            clearTimeout(timer);
            resolve();
          },
          { once: true },
        );
        extension.loseContext();
      }),
  );
  await checkTurning();
  console.log(
    "PASS sidebar player follows the mouse across motion preferences, dialog close and GPU recovery",
  );
} finally {
  await browser.close();
}
