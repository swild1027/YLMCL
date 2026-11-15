// Start dev:native; this covers UI/IPC behavior, not native JVM installation.
import { createRequire } from "node:module";
import assert from "node:assert/strict";
import fs from "node:fs";
const require = createRequire(import.meta.url);
const { chromium } = require(process.env.PLAYWRIGHT_MODULE || "playwright");
const browser = await chromium.launch({
  headless: true,
  executablePath: process.env.BROWSER_EXECUTABLE,
});
try {
  const page = await browser.newPage({
    viewport: { width: 1320, height: 960 },
  });
  await page.addInitScript(() => {
    window.__calls = [];
    window.__queries = {};
    window.__tasks = [];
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
      transformCallback: () => 1,
      convertFileSrc: (p) => p,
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
        if (cmd === "list_downloads")
          return { tasks: window.__tasks, issues: [] };
        if (cmd === "list_java" && window.__deferInventory) {
          const previous = structuredClone(window.__rows);
          return new Promise((resolve) => {
            window.__resolveInventory = () => resolve({ runtimes: previous });
          });
        }
        if (cmd === "list_java" || cmd === "scan_java")
          return { runtimes: window.__rows };
        if (cmd === "java_catalog")
          return new Promise((resolve) => {
            window.__queries[args.request.major] = resolve;
          });
        if (cmd === "start_download") return { task_id: "java-task" };
        if (cmd === "remove_managed_java")
          throw {
            code: "invalid_argument",
            message: "实例仍指定此 Java，请先更换。",
          };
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
  assert.equal(
    await page.locator(".java-layout details").getAttribute("open"),
    null,
  );
  await page.getByRole("button", { name: "卸载", exact: true }).click();
  await page.getByRole("button", { name: "确认卸载", exact: true }).click();
  await page.getByRole("alert").filter({ hasText: "实例仍指定" }).waitFor();
  assert.equal(await page.getByText("17.0.1", { exact: true }).count(), 1);
  await page.getByRole("button", { name: "取消", exact: true }).click();
  await page
    .getByLabel("Java 可执行文件路径", { exact: true })
    .fill("C:\\invalid.exe");
  await page.getByRole("button", { name: "添加", exact: true }).click();
  await page.getByRole("alert").filter({ hasText: "不是可用" }).waitFor();
  await page.getByText("下载并安装 Java", { exact: true }).click();
  await page.getByRole("button", { name: "查询可用版本", exact: true }).click();
  await page.waitForFunction(() => window.__queries[21]);
  await page.getByLabel("主版本", { exact: true }).fill("17");
  await page.getByRole("button", { name: "查询可用版本", exact: true }).click();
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
  await page.getByText("Java 17.0.2", { exact: true }).waitFor();
  assert.equal(
    await page.getByText("Java STALE-21", { exact: true }).count(),
    0,
  );
  assert.equal(await page.locator(".java-layout time[datetime]").count(), 1);
  await page.getByText("测试版", { exact: true }).last().waitFor();
  await page
    .locator(".java-release-row")
    .first()
    .getByRole("button", { name: "下载", exact: true })
    .click();
  const submission = await page.evaluate(() =>
    window.__calls.find((c) => c.cmd === "start_download"),
  );
  assert.equal(submission.args.recipe.kind, "java");
  assert.equal(submission.args.recipe.request.release.id, "b".repeat(64));
  fs.mkdirSync("target/java-ui-evidence", { recursive: true });
  await page.screenshot({
    path: "target/java-ui-evidence/desktop.png",
    fullPage: true,
  });
  await page.setViewportSize({ width: 900, height: 900 });
  await page.screenshot({
    path: "target/java-ui-evidence/compact.png",
    fullPage: true,
  });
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
  });
  await page.getByText("17.0.5", { exact: true }).waitFor();
  await page.evaluate(() => {
    window.__deferInventory = true;
    window.__tasks[0] = {
      ...window.__tasks[0],
      execution_id: "java-completed-2",
    };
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
  console.log(
    "PASS Java UI: collapsed catalog, protected removal, invalid path, stale query, release dates/types, pinned recipe, 900px no overflow, completion refresh, stale inventory isolation.",
  );
} finally {
  await browser.close();
}
