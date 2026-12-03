import { casePage, recordFailure } from "./caseTrace.mjs";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
const { chromium } = createRequire(import.meta.url)(
  process.env.PLAYWRIGHT_MODULE || "playwright",
);
const browser = await chromium.launch({
  executablePath: process.env.BROWSER_EXECUTABLE,
});
try {
  for (const scenario of [
    "workspace-failure",
    "server-failure",
    "account-failure",
    "cold-account",
  ]) {
    const page = await casePage(browser);
    try {
      await page.addInitScript((serverMode) => {
        if (serverMode) localStorage.setItem("ylmcl.lastWorkspace", "server");
        window.__TAURI_INTERNALS__ = {
          transformCallback: () => 1,
          async invoke(command) {
            if (command === "suite_info") return { installed: serverMode };
            if (command === "list_instances")
              return { instances: [], issues: [] };
            if (command === "list_accounts") return { accounts: [] };
            if (command === "launcher_state") return { settings: {} };
            if (command === "active_downloads") return { tasks: [] };
            throw Error(command);
          },
        };
        const seen = new Set();
        const show = HTMLDialogElement.prototype.showModal;
        HTMLDialogElement.prototype.showModal = function () {
          seen.add(this);
          return show.call(this);
        };
        window.openedDialogs = () => seen.size;
      }, scenario === "server-failure");
      let resume;
      const gate = new Promise((resolve) => {
        resume = resolve;
      });
      if (scenario === "workspace-failure")
        await page.route("**/PlayerWorkspace.tsx*", (route) => route.abort());
      else if (scenario === "server-failure")
        await page.route("**/ServerConsoleHost.tsx*", (route) => route.abort());
      else
        await page.route("**/NativeAccountDialog.tsx*", async (route) => {
          if (scenario === "account-failure") return route.abort();
          await gate;
          return route.continue();
        });
      await page.goto(process.env.FRONTEND_URL);
      if (scenario === "workspace-failure" || scenario === "server-failure") {
        await page.getByRole("button", { name: "重新加载" }).waitFor();
        continue;
      }
      const trigger = page.getByRole("button", { name: "账号与启动身份" });
      await trigger.click();
      const dialog = page.getByRole("dialog", { name: "账号管理" });
      await dialog.waitFor();
      if (scenario === "account-failure") {
        await dialog.getByRole("alert").waitFor();
        assert.equal(await page.locator(".app-shell").count(), 1);
      } else {
        await dialog.locator('[aria-busy="true"]').waitFor();
        resume();
        await dialog.getByRole("heading", { name: "默认启动身份" }).waitFor();
      }
      assert.equal(await page.evaluate(() => window.openedDialogs()), 1);
      await page.keyboard.press("Escape");
      await dialog.waitFor({ state: "detached" });
      assert.ok(await trigger.evaluate((el) => document.activeElement === el));
    } catch (error) {
      await recordFailure(browser);
      throw error;
    } finally {
      await page.close();
    }
  }
} finally {
  await browser.close();
}
