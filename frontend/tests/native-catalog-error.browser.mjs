// Run against pnpm dev:native; PLAYWRIGHT_MODULE and BROWSER_EXECUTABLE are optional.
import { createRequire } from "node:module";
import assert from "node:assert/strict";
const require = createRequire(import.meta.url);
const { chromium } = require(process.env.PLAYWRIGHT_MODULE || "playwright");
const browser = await chromium.launch({
  headless: true,
  executablePath: process.env.BROWSER_EXECUTABLE,
});
try {
  const page = await browser.newPage();
  await page.addInitScript(() => {
    let games = 0,
      components = 0;
    window.__TAURI_INTERNALS__ = {
      transformCallback: () => 1,
      convertFileSrc: (path) => path,
      invoke: async (cmd) => {
        if (cmd === "list_instances") return { instances: [], issues: [] };
        if (cmd === "launcher_state")
          return { isolation_policy: "off", settings: {} };
        if (cmd === "list_game_catalog") {
          if (++games <= 2)
            throw { code: "network_failed", message: "game offline" };
          return {
            source_id: "test",
            versions: [{ id: "A", channel: "release" }],
          };
        }
        if (cmd === "query_component_catalog") {
          if (++components === 1)
            throw { code: "network_failed", message: "component offline" };
          return {
            game_version: "A",
            source_id: "test",
            categories: [],
            components: [],
            failures: [
              {
                code: "network_failed",
                reason: "catalog_unavailable",
                message: "source timeout",
                retryable: true,
              },
            ],
          };
        }
        throw new Error("unmocked " + cmd);
      },
    };
  });
  await page.goto("http://127.0.0.1:1420/#download?category=game");
  await page
    .getByText("版本目录读取失败：game offline", { exact: false })
    .waitFor();
  await page.getByRole("button", { name: "重试" }).click();
  await page.getByRole("combobox", { name: /游戏版本/ }).selectOption("A");
  await page
    .getByText("组件目录读取失败：component offline", { exact: false })
    .waitFor();
  await page.getByRole("button", { name: "重试" }).click();
  await page
    .getByText("来源错误（catalog_unavailable）：source timeout")
    .waitFor();
  assert.equal(
    await page.getByText("没有可用组件", { exact: false }).count(),
    0,
  );
  console.log(
    "PASS: native catalog errors, retry, and source failures remain distinct from empty",
  );
} finally {
  await browser.close();
}
