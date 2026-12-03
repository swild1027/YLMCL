import {casePage,recordFailure} from "./caseTrace.mjs";
import { buildSuiteAssets } from "../../scripts/server-suite-assets.mjs";
import assert from "node:assert/strict";
import { createRequire } from "node:module";

const { chromium } = createRequire(import.meta.url)(
  process.env.PLAYWRIGHT_MODULE || "playwright",
);
const browser = await chromium.launch({
  headless: true,
  executablePath: process.env.BROWSER_EXECUTABLE,
});
try {
  const page = await casePage(browser);
  const playerChunks = [];
  page.on("request", (r) => {
    if (new URL(r.url()).pathname.endsWith("PlayerWorkspace.tsx"))
      playerChunks.push(r.url());
  });
  const assets = await buildSuiteAssets();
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
    if (!localStorage.getItem("fixture.initialized")) {
      localStorage.setItem("fixture.initialized", "yes");
      localStorage.setItem("ylmcl.lastWorkspace", "server");
      localStorage.setItem(
        "ylmcl.server-workspace.position",
        JSON.stringify({ server: "a", page: "logs" }),
      );
    }
    window.playerCalls = [];
    const info = new Promise((resolve) => {
      window.resolveSuite = () =>
        resolve({
          installed: localStorage.getItem("fixture.missing") !== "yes",
        });
    });
    window.__TAURI_INTERNALS__ = {
      transformCallback: () => 1,
      invoke: async (command, args) => {
        if (command === "suite_request") {
          const { op } = args.request;
          if (op === "hello") return { protocol: 1 };
          if (op === "list")
            return ["a", "b"].map((id) => ({
              id,
              name: "测试服 " + id,
              kind: "Forge",
              root: "C:/fixture/" + id,
            }));
          if (op === "preferences")
            return { jvmArgs: '-Xmx640M "-Dconfig=keep me"' };
          if (op === "details") return {};
          if (
            op === "runEvidence" ||
            op === "lineage" ||
            op === "pointActivity"
          )
            return null;
        }
        if (command === "host_memory_capacity")
          return {
            total_mb: 131072,
            available_mb: 100000,
            max_fixed_mb: 65536,
          };
        if (command === "list_java") return { runtimes: [] };
        if (command === "suite_info") return info;
        window.playerCalls.push(command);
        if (command === "list_instances") return { instances: [], issues: [] };
        if (command === "active_downloads") return { tasks: [] };
        if (command === "launcher_state") return { settings: {} };
        throw Error(command);
      },
    };
  });
  const base = process.env.FRONTEND_URL;
  await page.goto(base);
  await page.getByRole("status", { name: "正在打开工作区" }).waitFor();
  assert.equal(await page.locator(".sidebar,canvas").count(), 0);
  await page.evaluate(() => window.resolveSuite());
  await page.locator("iframe").waitFor();
  assert.equal(
    playerChunks.length,
    0,
    "a remembered operator launch must not fetch the player workspace",
  );
  assert.equal(
    await page.evaluate(() => window.playerCalls.includes("list_instances")),
    false,
  );
  const suite = page.frameLocator("iframe");
  await suite.getByRole("heading", { name: "我的服务器" }).waitFor();
  await suite.getByText("上次管理", { exact: true }).waitFor();
  await suite.getByRole("button", { name: "配置与扩展", exact: true }).click();
  await suite.getByRole("button", { name: "启动参数", exact: true }).click();
  const slider = suite.getByRole("slider");
  await slider.waitFor();
  assert.equal(
    await slider.getAttribute("max"),
    "131072",
    "the server UI must not borrow the player's 64-GiB policy",
  );
  await suite.getByRole("spinbutton", { name: "最大堆内存" }).fill("70000");
  await suite.getByRole("button", { name: "原生命令" }).click();
  const source = suite.getByRole("textbox", { name: "JVM 原生命令" });
  assert.equal(await source.inputValue(), '"-Dconfig=keep me" -Xmx70000M');
  await page.getByTitle("客户端模式").click();
  await page.locator(".sidebar").waitFor();
  await page.evaluate(() => {
    location.hash = "settings?section=defaults";
  });
  await page.getByTitle("服主端模式").click();
  await page.locator("iframe").waitFor();
  await suite.getByRole("heading", { name: "启动参数", exact: true }).waitFor();
  await suite.getByRole("button", { name: "原生命令" }).click();
  assert.equal(
    await source.inputValue(),
    '"-Dconfig=keep me" -Xmx70000M',
    "switching modes keeps the unsaved JVM draft",
  );
  await page.getByTitle("客户端模式").click();
  await page.waitForURL(/#settings\?section=defaults$/);
  assert.equal(
    await page.evaluate(() => localStorage.getItem("ylmcl.lastWorkspace")),
    "player",
  );
  await page.goto(base + "?coldplayer");
  await page.locator(".sidebar").waitFor();
  assert.ok(
    !page.url().includes("settings"),
    "ordinary player relaunch opens home",
  );
  await page.evaluate(() => {
    localStorage.setItem("fixture.missing", "yes");
    localStorage.setItem("ylmcl.lastWorkspace", "server");
  });
  await page.goto(base + "?missing");
  await page.evaluate(() => window.resolveSuite());
  await page.waitForURL(/#home$/);
  await page.locator(".sidebar").waitFor();
  assert.equal(
    await page.locator("iframe,dialog[open]").count(),
    0,
    "a retired remembered extension silently falls back",
  );
  await page.goto(base + "?shortcut#server-console");
  await page.evaluate(() => window.resolveSuite());
  await page.getByRole("dialog", { name: "扩展与模块" }).waitFor();
  console.log(
    "PASS cold player/operator routing, no player bootstrap, switch-back position, missing suite and explicit shortcut",
  );
} catch (error) {
  await recordFailure(browser);
  throw error;
} finally {
  await browser.close();
}
