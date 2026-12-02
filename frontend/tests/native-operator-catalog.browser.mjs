import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { buildSuiteAssets } from "../../scripts/server-suite-assets.mjs";
const { chromium } = createRequire(import.meta.url)(
  process.env.PLAYWRIGHT_MODULE || "playwright",
);
const browser = await chromium.launch({
  executablePath: process.env.BROWSER_EXECUTABLE,
  headless: true,
});
try {
  const page = await browser.newPage({ viewport: { width: 930, height: 740 } });
  const assets = buildSuiteAssets();
  await page.route("http://suiteasset.localhost/**", (r) => {
    const name = new URL(r.request().url()).pathname.slice(1);
    return r.fulfill({
      status: assets[name] ? 200 : 404,
      contentType:
        {
          "index.html": "text/html; charset=utf-8",
          "console.js": "application/javascript",
          "console.css": "text/css",
        }[name] ?? "text/plain",
      body: assets[name] ?? "",
    });
  });
  await page.addInitScript(() => {
    if (window !== top) return;
    localStorage.setItem("ylmcl.lastWorkspace", "server");
    let rows = [];
    const hit = {
      project_id: "target",
      title: "目录工具",
      source_id: "modrinth-v2",
      summary: "展示已核对的发行文件",
      game_versions: ["1.20.1"],
    };
    window.calls = [];
    window.__TAURI_INTERNALS__ = {
      transformCallback: () => 1,
      invoke: async (command, args) => {
        if (command === "suite_info") return { installed: true };
        const req = args?.request;
        if (command !== "suite_request" || !req) throw Error(command);
        window.calls.push(req);
        switch (req.op) {
          case "hello":
            return { protocol: 1 };
          case "list":
            return [];
          case "extensionSearch": {
            const q = req.query;
            if (q.search === "slow")
              await new Promise((r) => {
                window.finishSlow = r;
              });
            if (q.search === "fail") throw Error("本次来源不可达");
            const items =
              q.search === "none"
                ? []
                : [
                    {
                      ...hit,
                      title: q.search === "slow" ? "过期项目" : hit.title,
                    },
                  ];
            return {
              items,
              page: {
                offset: 0,
                limit: 12,
                total: items.length,
                has_more: false,
              },
            };
          }
          case "extensionFiles":
            return {
              title: hit.title,
              files: [
                {
                  file_id: "file1",
                  project_id: "target",
                  file_name: "probe.jar",
                  loaders: ["paper"],
                  game_versions: ["1.20.1"],
                  checksum: { algorithm: "sha1", value: "a".repeat(40) },
                },
              ],
              page: { has_more: false },
            };
          case "extensionAcquire": {
            const item = {
              title: hit.title,
              key: "k",
              choice: req.choice,
              at: 10,
              available: true,
            };
            window.working = true;
            await new Promise((resolve) => {
              window.finishTransfer = resolve;
            });
            window.working = false;
            rows = [item];
            return item;
          }
          case "extensionActivity":
            return {
              active: window.working
                ? [
                    {
                      key: "k",
                      name: "probe.jar",
                      phase: "downloading",
                      downloaded: 120,
                      total: 800,
                    },
                  ]
                : [],
            };
          case "extensionLibrary":
            return {
              items: rows,
              issues: [],
              active: window.working
                ? [
                    {
                      key: "k",
                      name: "probe.jar",
                      phase: "downloading",
                      downloaded: 120,
                      total: 800,
                    },
                  ]
                : [],
            };
          default:
            throw Error(req.op);
        }
      },
    };
  });
  await page.goto(process.env.FRONTEND_URL);
  const suite = page.frameLocator("iframe");
  await suite.getByRole("button", { name: "下载中心", exact: true }).click();
  const search = suite.getByRole("textbox", { name: "搜索服主资源" });
  const submit = async (text) => {
    await search.fill(text);
    await search.press("Enter");
  };
  await submit("slow");
  await page.waitForFunction(() => !!window.finishSlow);
  await submit("none");
  await suite.getByText(/当前条件没有匹配项目/).waitFor();
  await page.evaluate(() => window.finishSlow());
  assert.equal(await suite.getByText("过期项目").count(), 0);
  await submit("fail");
  await suite
    .getByRole("alert")
    .getByText("本次来源不可达", { exact: false })
    .waitFor();
  await submit("");
  await suite.locator('[data-project="target"]').click();
  await suite.getByRole("button", { name: "只下载", exact: true }).waitFor();
  assert.equal(
    await suite.getByRole("button", { name: "下载并准备安装" }).count(),
    0,
    "no server means no target writes",
  );
  await suite.getByRole("button", { name: "只下载", exact: true }).click();
  await page.waitForFunction(() => !!window.finishTransfer);
  await suite.getByRole("button", { name: "已下载", exact: true }).click();
  await suite.getByText("正在下载：probe.jar").waitFor();
  assert.equal(await suite.getByRole("progressbar").getAttribute("value"),"120");
  assert.equal(await suite.getByRole("progressbar").getAttribute("max"),"800");
  await page.evaluate(() => window.finishTransfer());
  await suite.getByText("probe.jar", { exact: true }).waitFor();
  await page.setViewportSize({ width: 390, height: 740 });
  assert.ok(
    await suite.locator("main").evaluate((e) => e.scrollWidth <= e.clientWidth),
  );
  assert.equal(
    await page.evaluate(() =>
      window.calls.some((r) => r.op === "extensionStage" || r.stage),
    ),
    false,
  );
  console.log(
    "PASS real packaged catalog: search, empty vs failure, stale response, no-target download, local shelf and narrow fit",
  );
} finally {
  await browser.close();
}
