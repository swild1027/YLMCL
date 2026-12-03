import {casePage,recordFailure} from "./caseTrace.mjs";
// Run against `pnpm dev:native`; PLAYWRIGHT_MODULE and BROWSER_EXECUTABLE
// identify an existing Playwright installation and Chromium-compatible browser.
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
    const calls = [];
    let instances = [];
    let selected = "";
    const unreadable = sessionStorage.getItem("unreadable-instance") === "yes";
    const state = () => ({
      selected_instance_id: unreadable ? "damaged" : selected,
      isolation_policy: "off",
      settings: {},
    });
    window.__testCalls = calls;
    window.__TAURI_INTERNALS__ = {
      transformCallback: () => 1,
      convertFileSrc: (path) => path,
      invoke: async (cmd, args) => {
        calls.push({ cmd, args });
        if (cmd === "list_version_pools") return { pools: [] };
        if (cmd === "list_instances" && unreadable)
          return {
            instances: [],
            issues: [
              {
                path: "test/damaged/instance.json",
                message: "invalid instance document (missing field settings)",
              },
            ],
          };
        if (cmd === "list_instances")
          return { instances, issues: [], selected_instance_id: selected };
        if (cmd === "launcher_state") return state();
        if (cmd === "get_appearance")
          return {
            target: args.target,
            display_name: "Player",
            model: "classic",
            source: "default",
          };
        if (cmd === "list_versions")
          return {
            versions: [{ id: "1.20.1", kind: "release", released: "" }],
          };
        if (cmd === "create_instance") {
          await new Promise(resolve => { window.finishCreate = resolve; });
          const request = args.request;
          const item = {
            id: "test-instance",
            name: request.name,
            schema_version: 1,
            game_dir: "test",
            source: { kind: "official", id: request.version },
            components: [{ id: "minecraft", version: request.version }],
            identity: { name: "Player", uuid: "test" },
            install_revision: 0,
            installed: false,
            selected: false,
            created_unix_ms: 0,
            updated_unix_ms: 0,
          };
          instances = [item];
          return item;
        }
        if (cmd === "select_instance") {
          selected = args.request.instance_id;
          return state();
        }
        if (cmd === "start_instance_install") return { job_id: "test-job" };
        if (cmd === "status") return { job_id: "test-job", state: "running" };
        throw new Error("Unmocked command: " + cmd);
      },
    };
  });
  await page.goto(
    (process.env.FRONTEND_URL || "http://127.0.0.1:1420") + "/#home",
  );
  await page.getByRole("heading", { name: "从第一个世界开始" }).waitFor();
  await page
    .getByRole("button", { name: "下载游戏", exact: true })
    .first()
    .click();
  await page.getByRole("heading", { name: "下载中心" }).waitFor();
  await page.getByText("手动创建实例", { exact: true }).click();
  await page.getByRole("button", { name: "创建游戏实例", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "创建游戏实例" });
  await dialog.getByLabel("实例名称").fill("Test instance");
  await dialog.getByLabel("Minecraft 精确版本").fill("1.20.1");
  await dialog.getByRole("button", { name: "创建实例", exact: true }).click();
  await page.waitForFunction(() => !!window.finishCreate);
  assert.equal(await dialog.getByRole("button", {name:"取消",exact:true}).isDisabled(), true);
  await page.keyboard.press("Escape");
  assert.equal(await dialog.isVisible(),true);
  await page.evaluate(() => window.finishCreate());
  await page.getByRole("heading", { name: "游戏实例", exact: true }).waitFor();
  await page.getByRole("button", { name: "继续安装", exact: true }).click();
  await page.waitForFunction(() =>
    window.__testCalls.some((call) => call.cmd === "start_instance_install"),
  );
  const calls = await page.evaluate(() => window.__testCalls);
  const create = calls.find((call) => call.cmd === "create_instance");
  assert.deepEqual(create.args.request, {
    name: "Test instance",
    version: "1.20.1",
  });
  const install = calls.find((call) => call.cmd === "start_instance_install");
  assert.equal(install.args.instanceId, "test-instance");

  await page.evaluate(() => {
    sessionStorage.setItem("unreadable-instance", "yes");
    location.hash = "#home";
  });
  await page.reload();
  await page.getByRole("heading", { name: "1 条实例记录需要检查" }).waitFor();
  assert.equal(
    await page.getByRole("heading", { name: "从第一个世界开始" }).count(),
    0,
  );
  await page.getByRole("button", { name: "查看实例记录" }).click();
  await page.getByRole("heading", { name: "运行与诊断" }).waitFor();
  await page.getByText("test/damaged/instance.json", { exact: true }).waitFor();
  await page
    .getByText("invalid instance document (missing field settings)", { exact: true })
    .waitFor();
  const reads = await page.evaluate(
    () => window.__testCalls.filter((call) => call.cmd === "list_instances").length,
  );
  await page.getByRole("button", { name: "重试读取" }).click();
  await page.waitForFunction(
    (count) => window.__testCalls.filter((call) => call.cmd === "list_instances").length > count,
    reads,
  );
  assert.equal(
    await page.evaluate(() =>
      window.__testCalls.some((call) => call.cmd === "get_appearance" && call.args.target.kind === "instance"),
    ),
    false,
  );
  console.log(
    "PASS: native first run, create and install, unreadable records and technical details",
  );
} catch (error) {
  await recordFailure(browser);
  throw error;
} finally {
  await browser.close();
}
