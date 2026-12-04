import {casePage,recordFailure} from "./caseTrace.mjs";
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
  const page = await casePage(browser);
  await page.addInitScript(() => {
    window.__calls = [];
    window.__resolveCatalog = {};
    window.__TAURI_INTERNALS__ = {
      metadata: {
        currentWindow: { label: "main" },
        currentWebview: { label: "main" },
      },
      transformCallback: () => 1,
      convertFileSrc: (path) => path,
      invoke: async (cmd, args) => {
        window.__calls.push({ cmd, args });
        if (cmd.startsWith("plugin:")) return;
        if (cmd === "get_appearance")
          return {
            target: { kind: "offline" },
            display_name: "Steve",
            model: "classic",
            source: "default",
          };
        if (cmd === "list_instances") return { instances: [], issues: [] };
        if (cmd === "launcher_state")
          return { isolation_policy: "off", settings: {} };
        if (cmd === "list_game_catalog")
          return {
            source_id: "test",
            latest_release: "B",
            latest_snapshot: "26.4-snapshot-8",
            versions: [
              { id: "A", channel: "release", released: "2026-10-01T08:00:00Z" },
              { id: "B", channel: "release", released: "2026-11-01T08:00:00Z" },
              {
                id: "26.4-snapshot-8",
                channel: "snapshot",
                released: "2026-11-10T14:20:00Z",
              },
              {
                id: "b1.7.3",
                channel: "historical",
                released: "2011-07-08T00:00:00Z",
              },
            ],
          };
        if (cmd === "query_component_catalog") {
          const {game_version, component_ids:[loader]} = args.request;
          const key = loader === "fabric" ? game_version : game_version + ":" + loader;
          if (loader === "forge") return {game_version,source_id:"test",categories:[],components:[],empty_reason:"no release"};
          return new Promise(resolve => window.__resolveCatalog[key] = resolve);
        }
        throw new Error("unmocked " + cmd);
      },
    };
  });
  page.setDefaultTimeout(10000);
  await page.goto(
    (process.env.FRONTEND_URL || "http://127.0.0.1:1420") +
      "/#download?category=game",
  );
  const search = page.getByRole("searchbox", { name: "搜索游戏版本" });
  await search.fill("26.4");
  await page.getByRole("region", { name: "版本搜索结果" })
    .getByRole("button", { name: /26.4-snapshot-8/ }).waitFor();
  await page.getByRole("heading", { name: "1 个匹配版本" }).waitFor();
  await search.fill("");

  const choose = async (id) => {
    const group = page
      .locator(".game-catalog-group")
      .filter({ has: page.locator("summary").filter({ hasText: "正式版" }) });
    if (!(await group.evaluate((element) => element.open)))
      await group.locator("summary").click();
    await group
      .getByRole("button", { name: new RegExp("^" + id + " ") })
      .click();
  };
  await choose("A");
  await page.waitForFunction(() => window.__resolveCatalog.A);
  await page.getByRole("button", { name: "返回游戏版本列表" }).click();
  assert.equal(await page.evaluate(() => document.activeElement.textContent.trim().startsWith("A")), true);
  await choose("B");
  await page.waitForFunction(() => window.__resolveCatalog.B);
  const cta = page.getByRole("button",{name:"下载并安装",exact:true});
  const beforeLoad = await cta.boundingBox();
  const component = page.locator(".component-group").filter({hasText:"Fabric Loader"});
  await component.getByText("查询中…").waitFor();
  await component.locator("summary").click();
  await component.getByRole("status").getByText(/正在查询/).waitFor();
  await page.evaluate(() =>
    window.__resolveCatalog.B({
      game_version: "B",
      source_id: "test",
      categories: [],
      failures: [
        {
          code: "network_failed",
          reason: "catalog_unavailable",
          message: "另一个来源暂不可用",
          retryable: true,
        },
      ],
      components: [
        {
          id: "fabric",
          display_name: "组件 B",
          game_version: "B",
          source_id: "test",
          availability: "compatibility_unknown",
          installable: true,
          versions: ["1","2","10"],
          version_details: [
            {
              version: "1",
              published_at: "2026-11-01T08:00:00Z",
              release_channel: "beta",
            },
          ],
        },
        {
          id: "unsupported",
          display_name: "不支持组件",
          game_version: "B",
          source_id: "test",
          availability: "not_adapted",
          installable: false,
          versions: ["2"],
        },
      ],
    }),
  );
  await component.getByRole("button", {name:/^10 发行类型未提供 发布时间未提供$/}).waitFor();
  const afterLoad = await cta.boundingBox();
  assert.ok(beforeLoad && afterLoad && Math.abs(beforeLoad.y-afterLoad.y) < 2, "optional loaders do not displace the primary action");
  assert.equal(await page.getByText("不支持组件", { exact: true }).count(), 0);
  assert.equal(await component.locator("li").nth(1).locator("strong").innerText(), "10");
  await page.locator(".component-group").filter({hasText:"NeoForge"}).getByText("查询中…").waitFor();
  await component.getByRole("button", { name: /^1 / }).click();
  await component.getByText("测试版 · Beta", { exact: true }).waitFor();
  await component.locator("time").filter({ hasText: "2026/11/01" }).waitFor();
  await page.evaluate(() =>
    window.__resolveCatalog.A({
      game_version: "A",
      source_id: "test",
      categories: [],
      components: [
        {
          id: "fabric",
          display_name: "旧组件 A",
          game_version: "A",
          source_id: "test",
          availability: "supported",
          versions: ["1"],
        },
      ],
    }),
  );
  assert.equal(await page.getByText("旧组件 A", { exact: true }).count(), 0);
  assert.equal(
    await component
      .locator("summary")
      .innerText()
      .then((s) => s.includes("1")),
    true,
  );
  if (process.env.SCREENSHOT_DIR) {
    const fs = await import("node:fs/promises");
    await fs.mkdir(process.env.SCREENSHOT_DIR, { recursive: true });
    await page.evaluate(() =>
      document.querySelector(".center-pane").scrollTo(0, 0),
    );
    if (await page.getByRole("button", {name:"关闭通知"}).count()) await page.getByRole("button", {name:"关闭通知"}).click();
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.screenshot({
      path: process.env.SCREENSHOT_DIR + "/components-desktop.png",
      fullPage: true,
    });
    await page.setViewportSize({ width: 900, height: 620 });
    await page.evaluate(() =>
      document
        .querySelector(".center-pane")
        .scrollTo({ top: 250, behavior: "instant" }),
    );
    await page.screenshot({
      path: process.env.SCREENSHOT_DIR + "/components-compact.png",
      fullPage: true,
    });
    await page.getByRole('button',{name:'下载并安装',exact:true}).scrollIntoViewIfNeeded();
    await page.screenshot({path:process.env.SCREENSHOT_DIR+'/components-compact-bottom.png'});
    assert.equal(
      await page.evaluate(
        () => document.documentElement.scrollWidth > innerWidth,
      ),
      false,
    );
  }
  await page.getByText("部分组件来源暂时不可用", { exact: true }).click();
  await page.evaluate(() => { delete window.__resolveCatalog.B; });
  await page.getByRole("button", { name: "重新读取组件" }).click();
  await page.waitForFunction(() => window.__resolveCatalog.B);
  assert.equal(
    await page
      .getByRole("button", { name: "下载并安装", exact: true })
      .isDisabled(),
    true,
  );
  await page.evaluate(() =>
    window.__resolveCatalog.B({
      game_version: "B",
      source_id: "test",
      categories: [],
      components: [],
      empty_reason: "no release",
    }),
  );
  await page
    .getByRole("status")
    .filter({ hasText: "此前选择的组件版本已不可用" })
    .waitFor();
  await component.getByText("没有可选发行版。").waitFor();
  assert.ok(await page.getByRole("button",{name:"下载并安装",exact:true}).isDisabled());
  await page.getByRole("button",{name:"确认改装原版"}).click();
  assert.equal(await page.getByRole("button",{name:"下载并安装",exact:true}).isEnabled(),true);
  await page.locator(".journey-plan").getByText("原版 · 不安装加载器").waitFor();
  await page.getByRole("button", { name: "返回游戏版本列表" }).click();
  assert.equal(
    await page.getByRole("region", { name: "基础组件选择" }).count(),
    0,
  );
  if (process.env.SCREENSHOT_DIR) {
    await page.setViewportSize({ width: 1280, height: 800 });
    const groups = await page.locator(".game-catalog-group").all();
    for (const group of groups) {
      if (await group.evaluate((item) => item.open))
        await group.locator("summary").click();
    }
    await page.evaluate(() =>
      document
        .querySelector(".center-pane")
        .scrollTo({ top: 0, behavior: "instant" }),
    );
    await page.screenshot({
      path: process.env.SCREENSHOT_DIR + "/games-collapsed.png",
    });
    for (const group of groups) {
      if (!(await group.evaluate((item) => item.open)))
        await group.locator("summary").click();
    }
    assert.equal(await page.locator(".game-catalog-group[open]").count(), 3);
    await page.locator(".center-pane").evaluate((main) => main.scrollTo(0, 0));
    await page.screenshot({
      path: process.env.SCREENSHOT_DIR + "/games-expanded.png",
    });
    await page.locator(".game-catalog-group").last().scrollIntoViewIfNeeded();
    await page.screenshot({
      path: process.env.SCREENSHOT_DIR + "/games-expanded-bottom.png",
    });
  }
  const calls = await page.evaluate(() =>
    window.__calls.filter((c) => c.cmd === "query_component_catalog"),
  );
  for (const loader of ["fabric","forge","neoforge"]) {
    assert.deepEqual(calls.filter(c=>c.args.request.component_ids[0]===loader).map(c=>c.args.request.game_version),loader==="neoforge" ? ["A","B"] : ["A","B","B"]);
  }
  console.log(
    "PASS: grouped game browser, collapsed compatible components, release facts, stale response suppression and compact layout",
  );
} catch (error) {
  await recordFailure(browser);
  throw error;
} finally {
  await browser.close();
}
