import {casePage,recordFailure} from "./caseTrace.mjs";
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
  const page = await casePage(browser);
  await page.addInitScript(() => {
    let games = 0,
      components = 0;
    window.__TAURI_INTERNALS__ = {
      transformCallback: () => 1,
      convertFileSrc: (path) => path,
      invoke: async (cmd, args) => {
        if (cmd === "list_instances") return { instances: [], issues: [] };
        if (cmd === "launcher_state")
          return { isolation_policy: "off", settings: {} };
        if (cmd === "list_game_catalog") {
          if (++games <= 2)
            throw {
              code: "network_failed",
              message:
                "http request failed for https://example.com/versions: dns error",
            };
          return {
            source_id: "test",
            versions: [{ id: "A", channel: "release" }],
          };
        }
        if (cmd === "query_component_catalog") {
          if (args.request.component_ids[0] !== "fabric") return {game_version:"A",source_id:"test",categories:[],components:[],empty_reason:"no release"};
          if (++components === 1)
            throw {
              code: "network_failed",
              message: "http 503 for https://example.com/components",
            };
          return {
            game_version: "A",
            source_id: "test",
            categories: [],
            components: [],
            failures: [
              {
                code: "network_failed",
                reason: "catalog_unavailable",
                message: "network timeout for https://example.com/components",
                retryable: true,
              },
            ],
          };
        }
        throw new Error("unmocked " + cmd);
      },
    };
  });
  await page.goto(
    (process.env.FRONTEND_URL || "http://127.0.0.1:1420") +
      "/#download?category=game",
  );
  await page
    .getByText("无法连接服务器。请检查网络连接，恢复后重试。", { exact: false })
    .waitFor();
  await page.getByRole("button", { name: "重试" }).click();
  await page
    .locator(".game-catalog-group > summary")
    .filter({ hasText: "正式版" })
    .click();
  await page.getByRole("button", { name: /^A / }).click();
  await page
    .getByText("服务器暂时不可用。请稍后重试。", { exact: false })
    .waitFor();
  await page.getByRole("button", { name: "重试" }).click();
  await page.getByText("部分组件来源暂时不可用").click();
  await page
    .getByText("等待服务器响应超时。请检查网络，稍后重试。", { exact: false })
    .waitFor();
  assert.equal(
    await page.getByText("没有可用组件", { exact: false }).count(),
    0,
  );
  console.log(
    "PASS: native catalog errors, retry, and source failures remain distinct from empty",
  );
} catch (error) {
  await recordFailure(browser);
  throw error;
} finally {
  await browser.close();
}
