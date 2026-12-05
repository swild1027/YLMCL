import {casePage,recordFailure} from "./caseTrace.mjs";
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
    window.__TAURI_INTERNALS__ = {
      metadata: {currentWindow:{label:"main"},currentWebview:{label:"main"}},
      transformCallback: () => 1,
      convertFileSrc: (p) => p,
      invoke: async (cmd, args) => {
        window.__calls.push({ cmd, args });
        if (cmd === "plugin:event|listen") return 1;
        if (cmd === "plugin:event|unlisten") return;
        if (cmd === "version_scan_bootstrap") return { active_scan: null, should_auto_scan: false };
        if(cmd==="list_accounts")return {accounts:[]};
        if(cmd==="list_instance_sessions"||cmd==="launch_attempts")return cmd==="launch_attempts"?[]:{sessions:[]};
        if(cmd==="get_version_settings")return {settings:{}};
        if(cmd==="launch_instance")return {state:"exited"};
        if (cmd === "list_instances") return { instances: window.installed ? ["same-instance","other-instance"].map(id=>({id,name:id==="same-instance"?"Survival":"另一份存档",installed:true,source:{id:"official"},identity:{name:"Player",uuid:"fixture"},components:[{id:"game",version:"1.20.1"}]})) : [] };
        if (cmd === "launcher_state")
          return { isolation_policy: "off", settings: {},selected_instance_id:"other-instance" };
        const other = {
          task_id: "other-job", execution_id: "other-execution",
          kind: "install", title: "另一个下载任务", instance_id: "other-instance",
          created_unix_ms: 0, state: "running", phase: "preparing",
        };
        if (cmd === "active_downloads") return { tasks: [other], revision: 1 };
        if (cmd === "download_history") return { tasks: [], next_offset: null, issues: [] };
        if (cmd === "status_download" && args.id === "other-job" && window.splitProgress) return {
          ...other, phase: "staging", ...window.splitProgress,
          execution: { progress: { completed: window.splitProgress.ready, total: 100 }, activity: null, failed_files: [], failed_files_dropped: 0 },
          stages: [{ id: "asset_mapping", state: "active", completed: 18, total: 80, unit: "files" }],
          previous_attempts: [], result: null,
        };
        if (cmd === "status_download") return {
          ...other,
          ...(args.id === "real-job" ? {
            task_id: "real-job", execution_id: "real-execution", title: "Survival",
            state: window.installed?"succeeded":"failed",instance_id:"same-instance", error: window.installed?null:{ message: "受控任务失败" },
          } : {}),
          execution: { activity: null, failed_files: [], failed_files_dropped: 0 },
          stages: window.installed ? [{id:"asset_mapping",state:"done",completed:2,total:2,unit:"files"}] : [], previous_attempts: [], network_bytes: 0,
          result: window.installed ? {tail_transfers:[{name:"music/fixture",host:"local.test",picked_after_ms:1,before_request_ms:20,switched_slow_tail:true,first_byte_ms:2100,body_ms:80,publish_ms:5}]} : null,
        };
        if (cmd === "list_game_catalog")
          return {
            source_id: "official",
            versions: [
              { id: "1.20.1", channel: "release" },
              { id: "20w14infinite", channel: "snapshot" },
              { id: "20w14a", channel: "snapshot" },
            ],
          };
        if (cmd === "query_component_catalog" && args.request.game_version === "20w14infinite")
          return { game_version: "20w14infinite", source_id: "official", categories: [], components: [], empty_reason: "无兼容组件" };
        if (cmd === "query_component_catalog" && args.request.component_ids[0] !== "fabric") return {game_version:"1.20.1",source_id:"test",categories:[],components:[],empty_reason:"no release"};
        if (cmd === "query_component_catalog")
          return {
            game_version: "1.20.1",
            source_id: "official",
            categories: [],
            components: [
              {
                id: "fabric",
                display_name: "Fabric",
                game_version: "1.20.1",
                source_id: "official",
                availability: "compatibility_unknown",
                installable: true,
                versions: ["0.20.1"],
              },
            ],
          };
        if (cmd === "create_and_install") {
          if (args.request.instance.version === "20w14infinite") return {
            dedupe_key: args.request.dedupe_key, instance_id:"default-vanilla",
            job_id:"vanilla-job", created_now: true, resumed:false, request_fingerprint:"named",
          };
          const count = Number(sessionStorage.getItem("attempts") || 0) + 1;
          sessionStorage.setItem("attempts", String(count));
          if (count === 1) {
            sessionStorage.setItem(
              "firstRequest",
              JSON.stringify(args.request),
            );
            await new Promise((resolve) => { window.releaseFirstInstall = resolve; });
            throw { message: "受控安装失败" };
          }
          return {
            dedupe_key: args.request.dedupe_key,
            instance_id: "same-instance",
            job_id: "real-job",
            created_now: false,
            resumed: true,
            request_fingerprint: "test",
          };
        }
        if (cmd === "status")
          return {
            job_id: "real-job",
            state: "failed",
            error: { message: "受控任务失败" },
          };
        if (cmd === "subscribe_job" || cmd === "unsubscribe_job") return;
        throw Error("unmocked " + cmd);
      },
    };
  });
  page.setDefaultTimeout(10000);
  await page.goto(
    (process.env.FRONTEND_URL || "http://127.0.0.1:1420") +
      "/#download?category=game",
  );
  const group = (name) => page.locator(".game-catalog-group").filter({
    has: page.locator("summary").filter({ hasText: name }),
  });
  const snapshots = group("测试版与快照");
  await snapshots.locator("summary").click();
  await snapshots.getByRole("button", { name: /^20w14a / }).waitFor();
  assert.equal(await snapshots.getByText("20w14infinite", { exact: true }).count(), 0);
  const specials = group("特殊版本");
  await specials.locator("summary").click();
  const special = specials.getByRole("button", { name: /^20w14infinite 特殊版本/ });
  await special.waitFor();
  const cover = await special.locator("img").evaluate(async (img) => {
    await img.decode();
    return img.currentSrc;
  });
  assert.match(cover, /end_stone/);
  await special.click();
  await page.getByText("此版本暂无可安装的附加组件，可以直接安装原版。").waitFor();
  assert.equal(await page.locator(".game-chosen-header img").evaluate(img => img.src), cover);
  await page.locator(".install-bench-heading").getByText(/原版 · 不安装加载器 · 20w14infinite/).waitFor();
  const install = page.getByRole("button", { name: "下载并安装", exact: true });
  const name = page.getByRole("textbox", { name: /^实例名称/ });
  assert.equal(await name.inputValue(), "Minecraft 20w14infinite");
  await name.fill("  ");
  assert.equal(await install.isEnabled(), true);
  if (process.env.YLMCL_ACQUIRE_EVIDENCE_DIR)
    await name.locator("xpath=ancestor::form").screenshot({
      path: process.env.YLMCL_ACQUIRE_EVIDENCE_DIR + "/留空名称仍可安装.png",
      animations:"disabled",
    });
  await install.click();
  await page.getByText("已提交「Minecraft 20w14infinite」的安装任务。", { exact: true }).waitFor();
  const vanilla = await page.evaluate(() => window.__calls.find(
    (call) => call.cmd === "create_and_install" && call.args.request.instance.version === "20w14infinite"
  ).args.request);
  assert.deepEqual(vanilla.instance, { name: "Minecraft 20w14infinite", version:"20w14infinite" });
  assert.equal(vanilla.installer_java, undefined);
  await page.getByRole("button", { name: "返回游戏版本列表" }).click();
  const search = page.getByRole("searchbox", { name: "搜索游戏版本" });
  await search.fill("20w14infinite");
  await page.getByRole("region", { name: "版本搜索结果" })
    .getByRole("button", { name: /^20w14infinite 特殊版本/ }).waitFor();
  await search.fill("");
  await page
    .locator(".game-catalog-group > summary")
    .filter({ hasText: "正式版" })
    .click();
  await page.getByRole("button", { name: /^1.20.1 / }).click();
  await page
    .locator(".component-group > summary")
    .filter({ hasText: "Fabric Loader" })
    .click();
  await page.getByRole("button", { name: /^0\.20\.1(?: |$)/ }).click();
  assert.equal(await name.inputValue(), "Minecraft 1.20.1 · Fabric");
  assert.equal(await install.isEnabled(), true);
  await page
    .getByRole("textbox", { name: /^实例名称/ })
    .fill("Survival");
  await page
    .getByRole("button", { name: "不添加 Fabric Loader", exact: true })
    .click();
  assert.equal(
    await page
      .getByRole("textbox", { name: /^实例名称/ })
      .inputValue(),
    "Survival",
  );
  await page.getByRole("button", { name: /^0\.20\.1(?: |$)/ }).click();
  await page.getByRole("button",{name:"返回游戏版本列表"}).click();
  await page.getByRole("button",{name:/^1.20.1 /}).click();
  await page.getByRole("button",{name:"下载并安装",exact:true}).waitFor();
  assert.equal(await page.getByLabel(/^实例名称/).inputValue(),"Survival");
  await page.locator(".journey-plan").getByText(/Fabric · 0\.20\.1/).waitFor();
  await page.getByText("高级选项",{exact:true}).click();
  await page.getByLabel("安装器 Java（可选）",{exact:true}).fill("test/installer-java");
  await page.getByRole("button", { name: "下载并安装", exact: true }).click();
  await page
    .locator('section[aria-label="游戏版本目录"] form')
    .evaluate((form) => form.requestSubmit());
  await page.waitForFunction(() => typeof window.releaseFirstInstall === "function");
  await page.evaluate(() => window.releaseFirstInstall());
  await page.getByText("受控安装失败", { exact: true }).waitFor();
  assert.equal(
    await page.evaluate(
      () => window.__calls.filter((c) => c.cmd === "create_and_install" && c.args.request.instance.version === "1.20.1").length,
    ),
    1,
  );
  await page.reload();
  await page
    .getByRole("button", { name: "继续安装", exact: true })
    .click();
  await page.waitForFunction(
    () => localStorage.getItem("ylmcl:acquisition-draft") === null,
  );
  const sent = await page.evaluate(
    () =>
      window.__calls.find((c) => c.cmd === "create_and_install").args.request,
  );
  const first = await page.evaluate(() =>
    JSON.parse(sessionStorage.getItem("firstRequest")),
  );
  assert.deepEqual(sent, first);
  assert.equal(sent.instance.name, "Survival");
  assert.equal(sent.instance.version, "1.20.1");
  assert.deepEqual(sent.instance.components, [
    { id: "fabric", version: "0.20.1" },
  ]);
  assert.ok(sent.dedupe_key);
  assert.equal(sent.installer_java,"test/installer-java");assert.equal(sent.instance.java,undefined);
  assert.equal(
    await page.evaluate(() =>
      window.__calls.some(
        (c) =>
          c.cmd === "create_instance" || c.cmd === "start_instance_install",
      ),
    ),
    false,
  );
  await page.getByText("已提交「Survival」的安装任务。", { exact: true }).waitFor();
  await page.getByRole("link", { name: "查看下载任务", exact: true }).click();
  await page.getByRole("heading", { name: "下载任务", exact: true }).waitFor();
  await page.getByRole("heading", { name: "Survival", exact: true }).waitFor({ timeout: 2500 });
  await page.evaluate(()=>{window.installed=true;location.hash="home"});
  await page.getByRole("heading",{name:"开始游戏",exact:true}).waitFor();
  await page.evaluate(()=>{location.hash="download?category=tasks&task=real-job"});
  await page.getByText(/查看安装过程 · 1 个阶段/).click();
  await page.getByText("整理本地资源路径",{exact:true}).waitFor();
  await page.getByText("文件与技术日志",{exact:true}).click();
  await page.getByText(/music\/fixture.*local.test.*曾因慢速换源.*2.1 s.*80 ms/).waitFor();
  if (process.env.SCREENSHOT_DIR) await page.locator(".native-job-log[open]").screenshot({ path: process.env.SCREENSHOT_DIR + "/download-tail-log.png" });
  await page.getByRole("button",{name:"启动游戏「Survival」",exact:true}).click();
  await page.waitForFunction(()=>window.__calls.some(c=>c.cmd==="launch_instance"));
  assert.deepEqual(await page.evaluate(()=>window.__calls.filter(c=>c.cmd==="launch_instance").map(c=>c.args.instanceId)),["same-instance"]);
  await page.evaluate(() => {
    window.splitProgress = { network_bytes: 0, ready: 18 };
    location.hash = "download?category=tasks&task=other-job";
  });
  const pair = page.locator(".task-progress-pair");
  const download = pair.getByRole("region", { name: "下载", exact: true });
  const localLane = pair.getByRole("region", { name: "安装与校验", exact: true });
  await download.getByText("0 B", { exact: true }).waitFor();
  await localLane.getByText("18%", { exact: true }).waitFor();
  await page.evaluate(() => { window.splitProgress.ready = 65; });
  await localLane.getByText("65%", { exact: true }).waitFor();
  assert.equal(await download.getByText("0 B", { exact: true }).count(), 1);
  assert.equal(await download.getByRole("progressbar").count(), 0);
  // Receiving bytes without a newly prepared file must only move the network reading.
  await page.evaluate(() => { window.splitProgress.network_bytes = 46.5 * 1024 * 1024; });
  await download.getByText("46.5 MiB", { exact: true }).waitFor();
  assert.equal(await localLane.getByRole("progressbar").getAttribute("aria-valuenow"), "65");
  const stages = page.locator(".journey-completed-stages").filter({ hasText: "整理本地资源路径" });
  assert.equal(await stages.getAttribute("open"), null);
  await stages.locator("summary").click();
  await stages.getByText("整理本地资源路径", { exact: true }).waitFor();
  await stages.locator("summary").click();
  if (process.env.SCREENSHOT_DIR) await pair.screenshot({ path: process.env.SCREENSHOT_DIR + "/split-progress.png" });
  await page.setViewportSize({width:390, height:844});
  await localLane.getByText("65%", {exact:true}).waitFor();
  const areas = await Promise.all([download.boundingBox(),localLane.boundingBox()]);
  assert.ok(areas[0] && areas[1] && areas[0].y + areas[0].height <= areas[1].y);
  if (process.env.SCREENSHOT_DIR) await pair.screenshot({ path: process.env.SCREENSHOT_DIR + "/split-progress-narrow.png" });
  console.log(
    "PASS: native empty-user catalog confirmation, persisted retry identity, independent network and installation progress at desktop and narrow widths",
  );
} catch (error) {
  await recordFailure(browser);
  throw error;
} finally {
  await browser.close();
}
