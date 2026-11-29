/** Product-UX study on the current native-mode React build. Uses synthetic IPC only. */
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const root = fileURLToPath(new URL("../../", import.meta.url));
const frontend = path.join(root, "frontend");
const require = createRequire(path.join(frontend, "package.json"));
if (process.argv.length !== 4)
  throw Error(
    "Usage: node probe-client-journeys.mjs <playwright-core module> <Edge executable>",
  );
const { chromium } = require(path.resolve(process.argv[2]));
const { build, preview } = await import(
  pathToFileURL(require.resolve("vite")).href
);
const parent = path.join(root, "target/client-experience-study");
mkdirSync(parent, { recursive: true });
const work = mkdtempSync(path.join(parent, "observations-"));
const options = {
  root: frontend,
  mode: "native",
  logLevel: "error",
  build: { outDir: path.join(work, "site"), emptyOutDir: false },
};
await build(options);
const server = await preview({
  ...options,
  preview: { host: "127.0.0.1", port: 0, open: false },
});
const url = "http://127.0.0.1:" + server.httpServer.address().port;
let browser;

function fixture(withEarlierRun) {
  const games = [
    ["forest", "林间生存"],
    ["valley", "河谷手记"],
  ].map(([id, name]) => ({
    schema_version: 1,
    id,
    name,
    game_dir: "study/" + id,
    source: { kind: "local", id: "local-version" },
    components: [
      { id: "game", version: "1.21.1" },
      { id: "fabric", version: "0.16.4" },
    ],
    identity: { name: "Miner", uuid: "fixture" },
    install_revision: 1,
    installed: true,
    selected: id === "forest",
    created_unix_ms: 1000,
    updated_unix_ms: 1000,
  }));
  const previous = {
    session_id: "earlier-success",
    instance_id: "forest",
    pid: 1024,
    owner_pid: 1023,
    state: "exited",
    started_unix_ms: 1000,
    ended_unix_ms: 2000,
    exit_code: 0,
    process_alive: false,
    log_path: "study/earlier.log",
    owned_by_this_process: false,
  };
  const calls = [];
  window.study = { calls, fastDelivered: false };
  const callbacks = new Map();
  window.__TAURI_INTERNALS__ = {
    metadata: {
      currentWindow: { label: "main" },
      currentWebview: { label: "main" },
    },
    transformCallback(fn) {
      const id = callbacks.size + 1;
      callbacks.set(id, fn);
      return id;
    },
    unregisterCallback(id) {
      callbacks.delete(id);
    },
    convertFileSrc(p) {
      return p;
    },
    async invoke(cmd, args = {}) {
      calls.push({
        cmd,
        instance: args.instanceId,
        source: args.request?.source,
        offset: args.request?.page?.offset,
      });
      if (cmd.startsWith("plugin:")) return 1;
      switch (cmd) {
        case "suite_info":
          return { installed: false };
        case "list_instances":
          return {
            instances: games,
            selected_instance_id: "forest",
            issues: [],
          };
        case "launcher_state":
          return { isolation_policy: "off", settings: {} };
        case "list_version_pools":
          return { pools: [], issues: [] };
        case "version_scan_bootstrap":
          return { should_auto_scan: false };
        case "list_accounts":
          return { accounts: [] };
        case "get_appearance":
          return {
            target: args.target,
            display_name: "Miner",
            model: "classic",
            source: "default",
          };
        case "active_downloads":
          return {
            tasks: [],
            latest_finished: null,
            revision: 0,
            java_revision: 0,
          };
        case "list_instance_sessions":
          return {
            sessions:
              withEarlierRun && args.instanceId === "forest" ? [previous] : [],
            issues: [],
          };
        case "launch_instance":
          throw {
            code: "install_failed",
            message: "cannot prepare game files: disk full",
          };
        case "instance_log_tail":
          return withEarlierRun ? "仅供对照：上一次游戏已正常退出。" : "";
        case "search_resources": {
          const { source, page, category } = args.request;
          if (source === "curseforge-v1" && page.offset > 0) {
            await new Promise((resolve) => {
              window.study.releaseSlow = resolve;
            });
          }
          const items = Array.from({ length: page.limit }, (_, i) => ({
            source_id: source,
            project_id: source + "-" + (page.offset + i),
            title: "资源 " + (page.offset + i),
            summary: "合成目录样本",
            downloads: 100,
            categories: ["utility"],
            updated_at: "2026-11-01T00:00:00Z",
            game_versions: ["1.21.1"],
            project_url:
              source === "modrinth-v2"
                ? "https://modrinth.com/mod/example"
                : "https://www.curseforge.com/minecraft/mc-mods/example",
          }));
          if (source === "modrinth-v2" && page.offset > 0)
            window.study.fastDelivered = true;
          return {
            category,
            page: { ...page, has_more: page.offset === 0 },
            items,
          };
        }
        default:
          throw Error("Study fixture has no " + cmd);
      }
    },
  };
}

const results = [];
try {
  browser = await chromium.launch({
    headless: true,
    executablePath: path.resolve(process.argv[3]),
  });
  async function open(hash, width, height, history = false) {
    const page = await browser.newPage({
      viewport: { width, height },
      colorScheme: "dark",
      reducedMotion: "reduce",
    });
    page.setDefaultTimeout(8000);
    await page.route(/^https?:/, (route) =>
      new URL(route.request().url()).origin === url
        ? route.continue()
        : route.abort(),
    );
    await page.addInitScript(fixture, history);
    await page.goto(url + "/#" + hash);
    return page;
  }

  const message = "磁盘空间不足。请释放一些空间后重试。";
  for (const [width, height] of [
    [1280, 820],
    [900, 620],
  ]) {
    for (const history of [false, true]) {
      const page = await open("home", width, height, history);
      const launcher = page.locator(".native-runtime-compact");
      await launcher
        .getByRole("button", { name: "启动游戏", exact: true })
        .click();
      await launcher.getByText(message, { exact: true }).waitFor();
      if (!history)
        await page.screenshot({
          path: path.join(work, "home-error-" + width + ".png"),
        });
      await launcher.getByRole("button", { name: "查看运行与诊断" }).click();
      const diag = page.locator(".native-diagnostics");
      await diag
        .getByRole("heading", { name: "运行与诊断", exact: true })
        .waitFor();
      await page.waitForFunction(
        () =>
          !document
            .querySelector(".runtime-sessions")
            ?.textContent?.includes("正在读取"),
      );
      await diag.getByRole("button", { name: "读取最近日志" }).click();
      await diag.locator(".runtime-log-section").waitFor();
      const logText = await diag.locator(".runtime-log-section").innerText();
      const target = await diag.locator("select").inputValue();
      const snapshot = {
        case: "pre-process-error",
        width,
        height,
        history,
        target,
        homeError: message,
        diagnosticsRetainsError: (await diag.innerText()).includes(message),
        sessions: await diag.locator(".runtime-sessions").innerText(),
        logText,
        launchCalls: await page.evaluate(
          () =>
            window.study.calls.filter((c) => c.cmd === "launch_instance")
              .length,
        ),
      };
      assert.equal(target, "forest");
      assert.equal(snapshot.launchCalls, 1);
      if (history) assert(logText.includes("上一次游戏已正常退出"));
      if (!history)
        await page.screenshot({
          path: path.join(work, "diagnostics-" + width + ".png"),
        });
      results.push(snapshot);
      await page.close();
    }
    for (const requested of ["valley", "deleted-game"]) {
      const page = await open("tools?instance=" + requested, width, height);
      const diag = page.locator(".native-diagnostics");
      await diag.locator("select").waitFor();
      const runtime = diag.locator("[data-action=launch]");
      await runtime.waitFor();
      await page.waitForFunction(
        () => !document.querySelector("[data-action=launch]")?.disabled,
      );
      const target = await diag.locator("select").inputValue();
      if (requested === "valley") assert.equal(target, "valley");
      results.push({
        case: "diagnostic-target",
        width,
        height,
        requested,
        target,
        launchEnabled: await runtime.isEnabled(),
        paneText: await diag.innerText(),
        launchCalls: await page.evaluate(
          () =>
            window.study.calls.filter((c) => c.cmd === "launch_instance")
              .length,
        ),
      });
      await page.close();
    }

    const page = await open("download?category=mod", width, height);
    await page.getByLabel("来源", { exact: true }).selectOption("all");
    await page.waitForFunction(() =>
      window.study.calls.some(
        (c) =>
          c.cmd === "search_resources" &&
          c.source === "curseforge-v1" &&
          c.offset === 0,
      ),
    );
    const rows = page.locator(".catalog-row");
    await rows.nth(19).waitFor();
    await page
      .locator(".center-pane")
      .evaluate((el) => el.scrollTo(0, el.scrollHeight));
    await page.waitForFunction(
      () =>
        window.study.fastDelivered &&
        typeof window.study.releaseSlow === "function",
    );
    await page.evaluate(
      () =>
        new Promise((resolve) =>
          requestAnimationFrame(() => requestAnimationFrame(resolve)),
        ),
    );
    const duringSlow = await rows.count();
    await page.evaluate(() => window.study.releaseSlow());
    await rows.nth(39).waitFor();
    results.push({
      case: "mixed-catalog",
      width,
      height,
      duringSlow,
      afterBoth: await rows.count(),
      pages: await page.evaluate(() =>
        window.study.calls
          .filter((c) => c.cmd === "search_resources")
          .map((c) => [c.source, c.offset]),
      ),
    });
    await page.close();
  }
  const report = { browser: browser.version(), scenarios: results };
  writeFileSync(
    path.join(work, "observations.json"),
    JSON.stringify(report, null, 2),
  );
  console.log(JSON.stringify({ work, ...report }));
} finally {
  await browser?.close();
  await server.close();
}
