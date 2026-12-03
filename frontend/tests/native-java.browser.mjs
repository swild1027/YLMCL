import {casePage,recordFailure} from "./caseTrace.mjs";
// Start dev:native; this covers UI/IPC behavior, not native JVM installation.
import { createRequire } from "node:module";
import assert from "node:assert/strict";
import { join } from "node:path";
const require = createRequire(import.meta.url);
const evidence = process.env.SCREENSHOT_DIR;
const { chromium } = require(process.env.PLAYWRIGHT_MODULE || "playwright");
const browser = await chromium.launch({
  headless: true,
  executablePath: process.env.BROWSER_EXECUTABLE,
});
try {
  const page = await casePage(browser, {
    viewport: { width: 1320, height: 960 },
  });
  await page.addInitScript(() => {
    window.__calls = [];
    window.__queries = {};
    window.__tasks = [];
    window.__inventoryUnreadable = sessionStorage.getItem("unreadable-java") === "yes";
    let revision = 0;
    let taskListener;
    const callbacks = new Map();
    window.__emitTaskChange = () => {
      revision += 1;
      taskListener?.({ event: "download-tasks-changed", id: 1, payload: revision });
    };
    window.__instance = {
      id: "gtnh",
      name: "GT New Horizons",
      game_dir: "C:\\games\\gtnh",
      source: { kind: "local", id: "prism" },
      components: [
        { id: "game", version: "1.7.10" },
        { id: "forge", version: "10.13.4" },
      ],
      identity: { name: "Player", uuid: "a".repeat(32) },
      installed: true,
      install_revision: 1,
      selected: true,
    };
    window.__pin = null;
    window.__deleteRejected = true;
    window.__rows = [
      {
        path: "C:\\runtime\\17\\bin\\java.exe",
        source: "managed",
        version: "17.0.1",
        major: 17,
        architecture: "x86_64",
        vendor: "Temurin",
        early_access: false,
        available: true,
        diagnostic: null,
        managed_id: "a".repeat(64),
      },
    ];
    window.__TAURI_INTERNALS__ = {
      metadata: {
        currentWindow: { label: "main" },
        currentWebview: { label: "main" },
      },
      transformCallback: (handler) => {
        const id = callbacks.size + 1;
        callbacks.set(id, handler);
        return id;
      },
      convertFileSrc: (p) => p,
      invoke: async (cmd, args) => {
        window.__calls.push({ cmd, args });
        if (cmd === "plugin:event|listen") {
          if (args.event === "download-tasks-changed") taskListener = callbacks.get(args.handler);
          return 1;
        }
        if (cmd.startsWith("plugin:")) return;
        if (cmd === "get_appearance")
          return {
            target: { kind: "offline" },
            display_name: "Steve",
            model: "classic",
            source: "default",
          };
        if (cmd === "list_instances")
          return {
            instances: [
              window.__instance,
              {
                ...window.__instance,
                id: "vanilla",
                name: "原版生存",
                selected: false,
                components: [{ id: "game", version: "26.3" }],
              },
              {
                ...window.__instance,
                id: "atm10",
                name: "All the Mods 10",
                selected: false,
                components: [
                  { id: "game", version: "1.21.1" },
                  { id: "neoforge", version: "21.1.215" },
                ],
              },
            ],
            selected_instance_id: "gtnh",
            issues: [],
          };
        if (cmd === "list_version_pools") return { pools: [] };
        if (cmd === "version_scan_bootstrap")
          return { should_auto_scan: false };
        if (cmd === "list_accounts") return { accounts: [] };
        if (cmd === "list_instance_sessions") return { sessions: [] };
        if (cmd === "launch_instance") {
          if (window.__windowFixture) {
            const send = callbacks.get(args.onProgress.id);
            send({ index: 0, message: "waiting_for_window" });
            window.__exitBeforeWindow = () => {
              window.__windowFixtureExited = true;
              send({ index: 1, message: "exited_before_window" });
            };
            return { state: "process_started", session_id: "window-fixture" };
          }
          if (args.downloadJava && window.__holdJavaDownload) {
            await new Promise((resolve) => { window.__finishJavaDownload = resolve; });
          }
          if (args.downloadJava && window.__javaDownloadFails) {
            throw { code: "network_failed", message: "Java 下载失败，请稍后重试。" };
          }
          if (args.downloadJava || args.forceJava) return {};
          throw { code: "java_not_found", message: "需要 Java 21。" };
        }
        if (cmd === "instance_log_tail" && window.__windowFixture && args.sessionId === "window-fixture") {
          return "started_unix_ms: 1000\n游戏正在加载\n" + (window.__windowFixtureExited
            ? "受控启动报错\nended_unix_ms: 2000\nstate: exited\nexit_code: 7\nreason: natural_exit\nprocess_alive: false\n"
            : "");
        }
        if (cmd === "instance_java_statuses")
          return [
            {
              instance_id: "gtnh",
              recommended_major: 21,
              compatible_majors: [17, 21, 25],
              configured_path: window.__pin,
              runtime:
                window.__rows.find((row) => row.path === window.__pin) ?? null,
            },
          ];
        if (cmd === "set_instance_java") {
          window.__pin = args.path;
          return;
        }
        if (cmd === "open_java_folder") return;
        if (cmd === "choose_java_executable") return "C:\\invalid.exe";
        if (cmd === "java_delete_preview")
          return {
            path: args.path,
            root: "C:\\runtime\\17",
            version: "17.0.1",
            instances: ["测试实例"],
          };
        if (cmd === "launcher_state")
          return { isolation_policy: "off", settings: {} };
        if (cmd === "active_downloads")
          return { tasks: [], latest_finished: window.__tasks.at(-1) ?? null, java_revision: revision, revision };
        if (window.__inventoryUnreadable && ["list_java", "scan_java"].includes(cmd))
          throw {
            code: "install_failed",
            message: "无法解析 Java 清单 test/java/inventory.json：missing field `schema_version`",
          };
        if (cmd === "list_java" && window.__deferInventory) {
          const previous = structuredClone(window.__rows);
          return new Promise((resolve) => {
            window.__resolveInventory = () => resolve({ runtimes: previous });
          });
        }
        if (["list_java", "scan_java", "discover_java"].includes(cmd))
          return { runtimes: window.__rows };
        if (cmd === "java_catalog" && window.__catalogFailure)
          throw {
            code: "network_failed",
            message:
              "http request failed for https://api.adoptium.net/v3/assets/feature_releases/25/ga: client error (Connect): dns error: 不知道这样的主机。(os error 11001)",
          };
        if (cmd === "java_catalog")
          return new Promise((resolve) => {
            window.__queries[args.request.major] = resolve;
          });
        if (cmd === "start_download") return { task_id: "java-task" };
        if (cmd === "delete_java") {
          if (window.__deleteRejected)
            throw {
              code: "invalid_argument",
              message: "此 Java 正在运行。",
            };
          window.__rows = window.__rows.filter((row) => row.path !== args.path);
          return { runtimes: window.__rows, failures: 0 };
        }
        if (cmd === "add_java")
          throw {
            code: "invalid_argument",
            message: "不是可用的 Java 可执行文件",
          };
        throw Error("unmocked " + cmd);
      },
    };
  });
  await page.goto(
    (process.env.FRONTEND_URL || "http://127.0.0.1:1420") + "/#java",
  );
  await page.getByRole("heading", { name: "Java 环境", exact: true }).waitFor();
  await page.getByText("17.0.1", { exact: true }).waitFor();
  await page.getByText("Java 17 · Eclipse Temurin", { exact: true }).waitFor();
  assert.equal(await page.locator(".java-runtime-cover").innerText(), "17");
  assert.equal(await page.locator(".java-catalog").getAttribute("open"), null);
  await page
    .getByRole("button", { name: "打开 Java 17.0.1 所在文件夹" })
    .click();
  await page.waitForFunction(() =>
    window.__calls.some((call) => call.cmd === "open_java_folder"),
  );
  await page.getByRole("button", { name: "删除 Java 17.0.1" }).click();
  await page
    .getByRole("dialog")
    .getByText(/测试实例/)
    .waitFor();
  await page.getByRole("button", { name: "确认删除", exact: true }).click();
  await page.getByRole("alert").filter({ hasText: "正在运行" }).waitFor();
  await page.getByRole("button", { name: "取消", exact: true }).click();
  assert.equal(await page.getByText("17.0.1", { exact: true }).count(), 1);
  const selection = page.getByRole("combobox", {
    name: "GT New Horizons 的 Java",
  });
  await selection.selectOption("C:\\runtime\\17\\bin\\java.exe");
  await page.waitForFunction(() => window.__pin !== null);
  await selection.selectOption("");
  await page.waitForFunction(() => window.__pin === null);
  await page.getByRole("button", { name: "添加 Java", exact: true }).click();
  await page.getByRole("alert").filter({ hasText: "不是可用" }).waitFor();
  await page.getByText("下载并安装 Java", { exact: true }).click();
  assert.equal(await page.getByLabel("适用游戏", { exact: true }).count(), 0);
  assert.equal(
    await page.getByLabel("主版本", { exact: true }).inputValue(),
    "",
  );
  await page
    .locator(".java-download-brand img")
    .evaluate((image) => image.decode());
  assert.equal(
    await page.evaluate(
      () =>
        window.__calls.filter((entry) => entry.cmd === "java_catalog").length,
    ),
    0,
  );
  await page.evaluate(() => {
    window.__catalogFailure = true;
  });
  await page.context().setOffline(true);
  await page.getByLabel("主版本", { exact: true }).selectOption("25");
  const networkAlert = page
    .getByRole("alert")
    .filter({ hasText: "无法读取 Java 版本列表" });
  await networkAlert
    .getByText("当前设备未连接网络。请连接网络后重试。")
    .waitFor();
  assert.doesNotMatch(
    await networkAlert.innerText(),
    /https?:|dns error|11001/,
  );
  if (evidence) {
    await networkAlert.scrollIntoViewIfNeeded();
    await page.screenshot({
      path: join(evidence, "java-disconnected.png"),
      animations: "disabled",
    });
  }
  await page.context().setOffline(false);
  await page.getByRole("button", { name: "重新查询" }).click();
  await networkAlert
    .getByText("无法连接服务器。请检查网络连接，恢复后重试。")
    .waitFor();
  await page.evaluate(() => {
    window.__catalogFailure = false;
  });
  await page.getByLabel("主版本", { exact: true }).selectOption("21");
  await page.waitForFunction(() => window.__queries[21]);
  await page.getByLabel("主版本", { exact: true }).selectOption("17");
  await page.waitForFunction(() => window.__queries[17]);
  await page.evaluate(() => {
    const release = {
      id: "b".repeat(64),
      major: 17,
      version: "17.0.2",
      image_type: "jre",
      architecture: "x64",
      os: "windows",
      release_channel: "release",
      published_at: "2026-10-22T12:00:00Z",
      size: 123456,
      sha256: "b".repeat(64),
      url: "https://github.com/adoptium/fixture.zip",
    };
    window.__queries[17]([
      release,
      {
        ...release,
        id: "c".repeat(64),
        sha256: "c".repeat(64),
        version: "17.0.3-ea",
        release_channel: "beta",
        published_at: null,
      },
    ]);
    window.__queries[21]([{ ...release, version: "STALE-21" }]);
  });
  await page
    .getByLabel("具体版本")
    .getByText(/17\.0\.2/)
    .waitFor({ state: "attached" });
  assert.equal(
    await page
      .getByLabel("具体版本")
      .getByText(/STALE-21/)
      .count(),
    0,
  );
  assert.equal(await page.locator(".java-layout time[datetime]").count(), 1);
  await page.getByRole("button", { name: "下载并安装", exact: true }).click();
  await page.getByRole("status").filter({ hasText: "已提交 Java 安装" }).waitFor();
  const submission = await page.evaluate(() =>
    window.__calls.find((c) => c.cmd === "start_download"),
  );
  assert.equal(submission.args.recipe.kind, "java");
  assert.equal(submission.args.recipe.request.release.id, "b".repeat(64));
  const grid = page.locator(".java-instance-grid");
  const assertComparableRows = async () => {
    const rows = await grid.locator("> li").evaluateAll(items => items.map(item => {
      const name = item.querySelector(".java-instance-name").getBoundingClientRect();
      const status = item.querySelector(".java-match-result").getBoundingClientRect();
      return { labelX: name.left, statusX: status.left, y: status.top, width: status.width };
    }));
    assert.ok(rows.every((row,i) => row.width > 0 && row.labelX === rows[0].labelX &&
      row.statusX === rows[0].statusX && (!i || row.y > rows[i-1].y)));
  };
  assert.equal(await grid.locator("> li").count(), 3);
  await assertComparableRows();
  if (evidence) {
    await page.screenshot({ path: join(evidence, "java-desktop.png"), fullPage: true });
  }
  await page.setViewportSize({ width: 900, height: 900 });
  await assertComparableRows();
  if (evidence) {
    await page.screenshot({ path: join(evidence, "java-compact.png"), fullPage: true });
  }
  const overflow = await page.locator(".java-layout").evaluate((el) => {
    const r = el.getBoundingClientRect();
    return {
      width: el.clientWidth,
      scroll: el.scrollWidth,
      children: [...el.querySelectorAll("*")]
        .filter((n) => n.getBoundingClientRect().right > r.right + 1)
        .map((n) => ({
          tag: n.tagName,
          cls: n.className,
          width: n.getBoundingClientRect().width,
          text: n.textContent.slice(0, 40),
        })),
    };
  });
  assert.equal(
    overflow.scroll <= overflow.width + 1,
    true,
    JSON.stringify(overflow),
  );
  // Completion uses the durable task observer; a late list must not undo a scan.
  await page.evaluate(() => {
    window.__rows[0] = { ...window.__rows[0], version: "17.0.5" };
    window.__tasks = [
      {
        task_id: "java-completed",
        execution_id: "java-completed-1",
        attempt: 1,
        kind: "java",
        title: "Java 17",
        instance_id: null,
        created_unix_ms: 1,
        updated_unix_ms: 2,
        state: "succeeded",
        phase: "completed",
        stages: [],
        execution: { job_id: "java-completed", state: "succeeded" },
        network_bytes: 1,
        verified_bytes: 1,
        total_bytes: 1,
        total_bytes_complete: true,
        can_pause: false,
        can_resume: false,
        can_cancel: false,
        can_retry: false,
        control_reason: null,
        error: null,
        persistence_error: null,
        result: {},
        previous_attempts: [],
        sources: [],
      },
    ];
    window.__emitTaskChange();
  });
  await page.getByText("17.0.5", { exact: true }).waitFor();
  await page.evaluate(() => {
    window.__deferInventory = true;
    window.__tasks[0] = {
      ...window.__tasks[0],
      execution_id: "java-completed-2",
    };
    window.__emitTaskChange();
  });
  await page.waitForFunction(() => !!window.__resolveInventory);
  await page.evaluate(() => {
    window.__deferInventory = false;
    window.__rows[0] = { ...window.__rows[0], version: "17.0.9" };
  });
  await page.getByRole("button", { name: "重新扫描", exact: true }).click();
  await page.getByText("17.0.9", { exact: true }).waitFor();
  await page.evaluate(() => window.__resolveInventory());
  await page.evaluate(
    () =>
      new Promise((resolve) =>
        requestAnimationFrame(() => requestAnimationFrame(resolve)),
      ),
  );
  assert.equal(await page.getByText("17.0.5", { exact: true }).count(), 0);
  assert(await page.getByText("17.0.9", { exact: true }).isVisible());
  await page.evaluate(() => {
    location.hash = "#home";
  });
  const launch = page.getByRole("button", { name: "启动游戏", exact: true });
  await launch.click();
  const dialog = page.getByRole("dialog", { name: "缺少适合此游戏的 Java" });
  assert(await dialog.getByRole("button", { name: "仍然启动" }).isDisabled());
  await dialog.getByRole("button", { name: "取消", exact: true }).click();
  assert.equal(
    await page.evaluate(
      () =>
        window.__calls.filter((call) => call.cmd === "launch_instance").length,
    ),
    1,
  );
  await launch.click();
  await dialog.getByRole("combobox").selectOption({ index: 1 });
  await dialog.getByRole("button", { name: "仍然启动" }).click();
  await page.waitForFunction(() =>
    window.__calls.some(
      (call) => call.cmd === "launch_instance" && call.args.forceJava,
    ),
  );
  await launch.click();
  await page.evaluate(() => { window.__javaDownloadFails = true; });
  const downloadAndLaunch = dialog.getByRole("button", { name: "下载并启动" });
  await downloadAndLaunch.click();
  await dialog.getByRole("alert").getByText(/Java 下载失败/).waitFor();
  await page.evaluate(() => { window.__javaDownloadFails = false; });
  await downloadAndLaunch.click();
  await dialog.waitFor({ state: "hidden" });
  await page.waitForFunction(() =>
    window.__calls.some(
      (call) => call.cmd === "launch_instance" && call.args.downloadJava,
    ),
  );

  await launch.click();
  await page.evaluate(() => { window.__holdJavaDownload = true; });
  await downloadAndLaunch.click();
  await page.waitForFunction(() => typeof window.__finishJavaDownload === "function");
  await dialog.getByRole("button", { name: "后台继续" }).click({ timeout: 2500 });
  await dialog.waitFor({ state: "hidden" });
  assert.ok(await page.getByRole("button", { name: "正在准备启动…" }).isDisabled());
  await page.evaluate(() => window.__finishJavaDownload());
  await page.evaluate(() => { window.__windowFixture = true; });
  await launch.click();
  await page.getByText("游戏进程已启动，正在等待游戏窗口", { exact: true }).waitFor();
  await page.getByLabel("最近启动日志", { exact: true }).getByText("游戏正在加载").waitFor();
  await page.evaluate(() => window.__exitBeforeWindow());
  await page.getByRole("alert").getByText("游戏进程在窗口出现前已退出").waitFor();
  await page.getByLabel("最近启动日志", { exact: true }).getByText(/受控启动报错/).waitFor();

  await page.evaluate(() => {
    sessionStorage.setItem("unreadable-java", "yes");
    location.hash = "#java";
  });
  await page.reload();
  const inventory = page.getByRole("region", { name: "已知 Java 环境" });
  const readFailure = inventory.getByRole("alert");
  await readFailure.getByText("无法读取本机 Java 清单。", { exact: true }).waitFor();
  assert.equal(await inventory.getByRole("heading", { name: /0 个/ }).count(), 0);
  assert.equal(await inventory.getByText(/未找到可运行的 Java/).count(), 0);
  assert.equal(await page.locator(".java-instance select").count(), 0);
  assert.equal(
    await page.evaluate(() =>
      window.__calls.some((call) => call.cmd === "instance_java_statuses"),
    ),
    false,
  );
  await inventory.getByText("查看读取原因", { exact: true }).click();
  await inventory.getByText(/inventory\.json.*missing field/).waitFor();
  const scan = page.getByRole("button", { name: "重新扫描", exact: true });
  await scan.click();
  await scan.waitFor();
  assert.equal(await page.getByRole("alert").count(), 1);
  await page.evaluate(() => { window.__inventoryUnreadable = false; });
  await scan.click();
  await inventory.getByRole("heading", { name: /1 个/ }).waitFor();
  const recoveredChoice = page.getByRole("combobox", { name: "GT New Horizons 的 Java" });
  await recoveredChoice.waitFor();
  assert(await recoveredChoice.isEnabled());
  assert.equal(await readFailure.count(), 0);

  await page.evaluate(() => { window.__rows = []; });
  await scan.click();
  await inventory.getByRole("heading", { name: /0 个/ }).waitFor();
  await inventory.getByText(/未找到可运行的 Java/).waitFor();
  console.log(
    "PASS Java UI: inventory, protected removal, switching, stale requests, technical read failure, scan recovery and a confirmed empty inventory.",
  );
} catch (error) {
  await recordFailure(browser);
  throw error;
} finally {
  await browser.close();
}
