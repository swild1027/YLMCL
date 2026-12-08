import {casePage,recordFailure} from "./caseTrace.mjs";
import assert from "node:assert/strict";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const { chromium } = require(process.env.PLAYWRIGHT_MODULE || "playwright");
const browser = await chromium.launch({
  headless: true,
  executablePath: process.env.BROWSER_EXECUTABLE,
});
try {
  const page = await casePage(browser);
  let consoleHostRequested = false;
  page.on("request", (request) => {
    if (new URL(request.url()).pathname.includes("/ServerConsoleHost")) {
      consoleHostRequested = true;
    }
  });
  await page.addInitScript(() => {
    if (window !== top) return;
    let installed = false;
    window.pickedPackage = null;
    window.__TAURI_INTERNALS__ = {
      transformCallback: () => 1,
      invoke: async (command) => {
        if (command === "suite_info") return { installed };
        if (command === "suite_pick") return window.pickedPackage;
        if (command === "suite_install_local") {
          if (window.pickedPackage === "damaged.zip")
            throw Error("签名验证失败");
          installed = true;
          return "signed";
        }
        if (command === "suite_deactivate") {
          installed = false;
          return;
        }
        if (command === "launcher_state") return { settings: {} };
        if (command === "list_instances") return { instances: [], issues: [] };
        if (command === "active_downloads") return { tasks: [] };
        throw Error("Unexpected command " + command);
      },
    };
  });
  await page.goto(process.env.FRONTEND_URL);
  const serverTab = page.getByRole("button", { name: "服主端模式" });
  const trigger = page.getByRole("button", { name: "扩展与模块" });
  const drawer = page.getByRole("dialog", { name: "扩展与模块" });
  assert.equal(await serverTab.count(), 0);
  await trigger.click();
  await drawer.waitFor({ state: "visible" });
  assert.deepEqual(
    await page.locator(".sidebar, .titlebar, .extension-drawer").evaluateAll(
      (surfaces) => surfaces.map((surface) => getComputedStyle(surface).backdropFilter),
    ),
    ["none", "none", "none"],
  );
  await page.keyboard.press("Escape");
  await drawer.waitFor({ state: "hidden" });
  assert.equal(
    await trigger.evaluate((node) => node === document.activeElement),
    true,
  );
  const media = await page.context().newCDPSession(page);
  await media.send("Emulation.setEmulatedMedia", {
    features: [{ name: "prefers-reduced-transparency", value: "reduce" }],
  });
  await trigger.click();
  await drawer.waitFor({ state: "visible" });
  assert.deepEqual(
    await drawer.evaluate((node) => {
      const panel = getComputedStyle(node);
      const scrim = getComputedStyle(node, "::backdrop");
      const heading = getComputedStyle(node.querySelector(".dialog-heading"));
      const canvas = getComputedStyle(document.documentElement);
      return {
        preference: matchMedia("(prefers-reduced-transparency: reduce)").matches,
        solidPanel: panel.backgroundColor === heading.backgroundColor,
        solidScrim: scrim.backgroundColor === canvas.backgroundColor,
        panelAnimation: panel.animationName,
        scrimAnimation: scrim.animationName,
      };
    }),
    {
      preference: true,
      solidPanel: true,
      solidScrim: true,
      panelAnimation: "none",
      scrimAnimation: "none",
    },
  );
  await page.keyboard.press("Escape");
  await drawer.waitFor({ state: "hidden" });
  await media.send("Emulation.setEmulatedMedia", { features: [] });
  await media.detach();
  await trigger.click();
  const load = drawer.getByRole("button", { name: "载入此模块" });
  await load.click();
  assert.equal(await serverTab.count(), 0);
  await page.evaluate(() => {
    window.pickedPackage = "damaged.zip";
  });
  await load.click();
  await drawer.getByText("正在校验并载入模块…").waitFor();
  assert.equal(await serverTab.count(), 0);
  await drawer
    .getByRole("alert")
    .getByText(/签名验证失败/)
    .waitFor();
  assert.equal(await serverTab.count(), 0);
  assert.equal(consoleHostRequested, false, "client mode and extension preview must not load the console host");
  await page.evaluate(() => {
    window.pickedPackage = "signed.zip";
  });
  await load.click();
  await drawer.getByText("正在校验并载入模块…").waitFor();
  assert.equal(await serverTab.count(), 0);
  await drawer.waitFor({ state: "hidden" });
  await page.locator('.server-tab[aria-current="page"]').waitFor();
  assert.ok(page.url().endsWith("#server-console"));
  assert.equal(consoleHostRequested, true, "entering server mode loads the console host on demand");
  await trigger.click();
  await drawer.getByRole("button", { name: "停用套件" }).click();
  await drawer.getByText(/套件已停用/).waitFor();
  assert.equal(await serverTab.count(), 0);
  console.log(
    "PASS: extension drawer, cancel, signature error, loading, automatic mode entry and removal",
  );
} catch (error) {
  await recordFailure(browser);
  throw error;
} finally {
  await browser.close();
}
