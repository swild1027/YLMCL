import { casePage, recordFailure } from "./caseTrace.mjs";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import path from "node:path";

const require = createRequire(import.meta.url);
const { chromium } = require(process.env.PLAYWRIGHT_MODULE || "playwright");
const browser = await chromium.launch({
  executablePath: process.env.BROWSER_EXECUTABLE,
  args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader"],
});
try {
  const page = await casePage(browser, {
    viewport: { width: 1280, height: 820 },
  });
  // A marker on the front face lets us test what moves on screen, not just
  // the displayed angle (which can agree with the input while the view is reversed).
  const testSkin = await page.evaluate(() => {
    const atlas = document.createElement("canvas");
    atlas.width = atlas.height = 64;
    const ctx = atlas.getContext("2d");
    ctx.fillStyle = "#697982";
    ctx.fillRect(0, 0, 32, 16);
    ctx.fillRect(0, 16, 64, 16);
    ctx.fillRect(16, 48, 32, 16);
    ctx.fillStyle = "#ff00ff";
    ctx.fillRect(10, 10, 4, 4);
    return atlas.toDataURL().split(",")[1];
  });
  await page.route("**/minecraft/steve.png", (route) =>
    route.fulfill({
      body: Buffer.from(testSkin, "base64"),
      contentType: "image/png",
    }),
  );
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
  async function checkOrbitDirection(dialog) {
    const orbit = dialog.getByRole("group", { name: /人物三维预览/ });
    const model = orbit.locator("canvas");
    async function marker() {
      await frames();
      const screenshot = await model.screenshot({ animations: "disabled" });
      return page.evaluate(async (base64) => {
        const img = new Image();
        img.src = "data:image/png;base64," + base64;
        await img.decode();
        const surface = document.createElement("canvas");
        surface.width = img.width;
        surface.height = img.height;
        const ctx = surface.getContext("2d");
        ctx.drawImage(img, 0, 0);
        const { data } = ctx.getImageData(0, 0, img.width, img.height);
        let x = 0,
          y = 0,
          count = 0;
        for (let i = 0; i < data.length; i += 4) {
          if (data[i] < 100 || data[i + 1] > 50 || data[i + 2] < 100) continue;
          x += (i / 4) % img.width;
          y += Math.floor(i / 4 / img.width);
          count++;
        }
        return count
          ? { x: x / count, y: y / count, height: img.height, width: img.width }
          : null;
      }, screenshot.toString("base64"));
    }
    const front = await marker();
    assert.ok(front, "the front of the test skin is rendered");
    const drag = async (direction) => {
      const box = await model.boundingBox();
      const x = box.x + (front.x / front.width) * box.width;
      const y = box.y + (front.y / front.height) * box.height;
      await page.mouse.move(x, y);
      await page.mouse.down();
      await page.mouse.move(x + direction * 60, y, { steps: 4 });
      await page.mouse.up();
    };
    for (const direction of [1, -1]) {
      const side = direction > 0 ? "右" : "左";
      for (const [label, turn] of [
        ["drag", () => drag(direction)],
        [
          "button",
          () =>
            dialog.getByRole("button", { name: `向${side}旋转人物` }).click(),
        ],
        ["key", () => orbit.press(direction > 0 ? "ArrowRight" : "ArrowLeft")],
      ]) {
        await turn();
        const turned = await marker();
        if (label === "drag" && process.env.YLMCL_ORBIT_EVIDENCE)
          await dialog.screenshot({
            path: path.join(
              process.env.YLMCL_ORBIT_EVIDENCE,
              `向${side}拖拽.png`,
            ),
            animations: "disabled",
          });
        assert.ok(
          turned && (turned.x - front.x) * direction > 2,
          `${label}: the face should move ${side} from ${front.x}, got ${turned?.x}`,
        );
        if (label === "drag")
          await dialog
            .getByRole("button", { name: "复位", exact: true })
            .click();
        else await orbit.press("Home");
        const reset = await marker();
        assert.ok(
          reset && Math.abs(reset.x - front.x) < 1,
          "reset restores the front view",
        );
      }
    }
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
  // Record nodes, not effect counts: React's dev StrictMode may replay effects
  // on one node. A loading modal followed by a real modal would restart the backdrop.
  await page.evaluate(() => {
    const shell = document.querySelector(".app-shell");
    const sidebarModel = document.querySelector(".sidebar-bottom canvas");
    const shown = [];
    const previewContexts = [];
    const getContext = HTMLCanvasElement.prototype.getContext;
    HTMLCanvasElement.prototype.getContext = function (kind, ...options) {
      if (kind === "webgl2" && this.closest(".skin-orbit")) {
        previewContexts.push(this.closest("dialog")?.matches(":modal"));
      }
      return getContext.call(this, kind, ...options);
    };
    const observer = new MutationObserver((records) => {
      for (const record of records) {
        for (const node of record.addedNodes) {
          if (!(node instanceof Element)) continue;
          for (const dialog of node.matches("dialog")
            ? [node]
            : node.querySelectorAll("dialog")) {
            if (!shown.includes(dialog)) shown.push(dialog);
          }
        }
      }
    });
    observer.observe(document.body, { childList: true, subtree: true });
    window.wardrobeCheck = {
      shell,
      sidebarModel,
      shown,
      observer,
      previewContexts,
      getContext,
    };
  });
  for (const count of [1, 2]) {
    await page.locator(".player-model__open").click();
    const dialog = page.getByRole("dialog", { name: "玩家外观" });
    await page.waitForFunction(
      (n) => window.wardrobeCheck.previewContexts.length >= n,
      count,
    );
    assert.deepEqual(
      await page.evaluate(() => window.wardrobeCheck.previewContexts),
      Array(count).fill(true),
      "only an already-open wardrobe may create a preview context",
    );
    await dialog.locator(".skin-orbit canvas").waitFor();
    assert.equal(
      await page.evaluate(() => window.wardrobeCheck.shown.length),
      count,
      "cold and warm opens must each mount only the wardrobe dialog",
    );
    if (count === 1) {
      assert.ok(
        (await pose(false)).equals(await pose(true)),
        "modal pauses the background player",
      );
      await checkOrbitDirection(dialog);
      await page.keyboard.press("Escape");
    } else {
      await dialog.getByRole("button", { name: "关闭对话框" }).click();
    }
    await dialog.waitFor({ state: "detached" });
    assert.ok(
      await page.evaluate(() => {
        const { shell, sidebarModel } = window.wardrobeCheck;
        return (
          shell === document.querySelector(".app-shell") &&
          sidebarModel === document.querySelector(".sidebar-bottom canvas") &&
          document.activeElement?.matches(".player-model__open")
        );
      }),
      "closing restores focus to the original player without remounting the shell",
    );
  }
  await page.evaluate(() => {
    window.wardrobeCheck.observer.disconnect();
    HTMLCanvasElement.prototype.getContext = window.wardrobeCheck.getContext;
  });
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
    "PASS wardrobe follows drag, keys and buttons; reset, focus, sidebar tracking and GPU recovery are preserved",
  );
} catch (error) {
  await recordFailure(browser);
  throw error;
} finally {
  await browser.close();
}
