// Start pnpm dev:native first; supply an existing Playwright/browser via env.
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
    window.__calls = [];
    window.__resolveCatalog = {};
    window.__TAURI_INTERNALS__ = {
      transformCallback: () => 1,
      convertFileSrc: (path) => path,
      invoke: async (cmd, args) => {
        window.__calls.push({ cmd, args });
        if (cmd === "list_instances") return { instances: [], issues: [] };
        if (cmd === "launcher_state")
          return { isolation_policy: "off", settings: {} };
        if (cmd === "list_game_catalog")
          return {
            source_id: "test",
            versions: [
              { id: "A", channel: "release" },
              { id: "B", channel: "release" },
            ],
          };
        if (cmd === "query_component_catalog")
          return new Promise(
            (resolve) =>
              (window.__resolveCatalog[args.request.game_version] = resolve),
          );
        throw new Error("unmocked " + cmd);
      },
    };
  });
  page.setDefaultTimeout(10000);
  await page.goto(
    (process.env.FRONTEND_URL || "http://127.0.0.1:1420") +
      "/#download?category=game",
  );
  assert.equal(
    await page.getByRole("searchbox", { name: "搜索游戏" }).count(),
    0,
  );
  await page.getByRole("combobox", { name: /游戏版本/ }).selectOption("A");
  await page.waitForFunction(() => window.__resolveCatalog.A);
  await page.getByRole("combobox", { name: /游戏版本/ }).selectOption("B");
  await page.waitForFunction(() => window.__resolveCatalog.B);
  await page.evaluate(() =>
    window.__resolveCatalog.B({
      game_version: "B",
      source_id: "test",
      categories: [],
      components: [
        {
          id: "new",
          display_name: "组件 B",
          game_version: "B",
          source_id: "test",
          availability: "compatibility_unknown",
          installable: true,
          versions: ["1"],
        },
        {
          id: "verified",
          display_name: "组件 C",
          game_version: "B",
          source_id: "test",
          availability: "supported",
          versions: ["2"],
        },
      ],
    }),
  );
  await page.getByText("组件 B", { exact: true }).waitFor();
  assert.equal(
    await page.getByLabel("组件 C版本").locator('option[value="2"]').count(),
    1,
  );
  await page.getByLabel("组件 B版本").selectOption("1");
  assert.equal(await page.getByLabel("组件 B版本").inputValue(), "1");
  await page.evaluate(() =>
    window.__resolveCatalog.A({
      game_version: "A",
      source_id: "test",
      categories: [],
      components: [
        {
          id: "old",
          display_name: "组件 A",
          game_version: "A",
          source_id: "test",
          availability: "supported",
          versions: ["1"],
        },
      ],
    }),
  );
  await page.waitForTimeout(100);
  assert.equal(await page.getByText("组件 A", { exact: true }).count(), 0);
  assert.equal(await page.getByText("组件 B", { exact: true }).count(), 1);
  await page.getByRole("combobox", { name: /游戏版本/ }).selectOption("");
  assert.equal(await page.getByLabel("组件 B版本").count(), 0);
  await page
    .getByRole("combobox", { name: "版本类别" })
    .selectOption("snapshot");
  await page.waitForFunction(() =>
    window.__calls.some(
      (c) =>
        c.cmd === "list_game_catalog" && c.args.request.channel === "snapshot",
    ),
  );
  const calls = await page.evaluate(() =>
    window.__calls.filter((c) => c.cmd === "query_component_catalog"),
  );
  assert.deepEqual(
    calls.map((c) => c.args),
    [{ request: { game_version: "A" } }, { request: { game_version: "B" } }],
  );
  await page.getByText("手动创建实例", { exact: true }).click();
  assert.equal(
    await page
      .getByRole("button", { name: "创建游戏实例", exact: true })
      .count(),
    1,
  );
  console.log(
    "PASS: native catalog request envelopes, stale response suppression and creation fallback",
  );
} finally {
  await browser.close();
}
