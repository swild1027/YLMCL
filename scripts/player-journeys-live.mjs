import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createRequire } from "node:module";
import fs from "node:fs/promises";
import net from "node:net";
import path from "node:path";
import { setTimeout as sleep } from "node:timers/promises";

const [exe, scratch] = process.argv.slice(2);
if (![exe, scratch].every((x) => x && path.isAbsolute(x)))
  throw Error("Expected absolute candidate executable and output directory");
const { chromium } = createRequire(import.meta.url)(
  process.env.PLAYWRIGHT_MODULE || "playwright",
);
const dir = await fs.mkdtemp(path.join(scratch, "live-")),
  data = path.join(dir, "data"),
  profile = path.join(dir, "webview");
await fs.mkdir(data);
await fs.writeFile(
  path.join(data, "version-scan.json"),
  JSON.stringify({ schema_version: 1, automatic_started_unix_ms: 1 }),
);
const server = net.createServer();
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const port = server.address().port;
await new Promise((r) => server.close(r));
const child = spawn(
  exe,
  ["--data-dir=" + data, "--webview-data-dir=" + profile],
  {
    windowsHide: true,
    stdio: "ignore",
    env: {
      ...process.env,
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: "--remote-debugging-port=" + port,
    },
  },
);
let browser, page;
const result = { exe, dir, data, profile };
async function step(name, fn) {
  console.log(name);
  await fn();
  result.lastStep = name;
  await fs.writeFile(
    path.join(dir, "journey.json"),
    JSON.stringify(result, null, 2),
  );
}
try {
  for (let i = 0; i < 150; i++) {
    if (child.exitCode !== null) throw Error("Desktop exited");
    try {
      if ((await fetch("http://127.0.0.1:" + port + "/json/list")).ok) break;
    } catch {}
    await sleep(200);
  }
  browser = await chromium.connectOverCDP("http://127.0.0.1:" + port);
  page = browser.contexts()[0].pages()[0];
  page.setDefaultTimeout(45000);
  await page.waitForFunction(
    () =>
      location.hostname === "tauri.localhost" &&
      !!window.__TAURI_INTERNALS__?.invoke,
  );
  const invoke = (cmd, args = {}) =>
    page.evaluate(
      ([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a),
      [cmd, args],
    );
  const go = (hash) =>
    page.evaluate((v) => {
      location.hash = v;
    }, hash);
  const title = "林间生存 · Fabric";
  await step("选择真实版本和加载器", async () => {
    await go("download?category=game");
    await page.getByLabel("搜索游戏版本").fill("1.20.1");
    await page
      .getByRole("button", { name: /^1\.20\.1(?:\s|$)/ })
      .first()
      .click();
    const fabric = page.locator(".component-group").filter({
      has: page
        .locator("summary strong")
        .filter({ hasText: /^Fabric(?: Loader)?$/i }),
    });
    await fabric.locator("summary").click();
    await fabric
      .locator(".component-version-row")
      .filter({ hasText: /\d+\.\d+/ })
      .first()
      .click();
    await page.getByLabel("实例名称", { exact: true }).fill(title);
    result.plan = await page.locator(".journey-plan").innerText();
    await page.screenshot({ path: path.join(scratch, "01-build-plan.png") });
  });
  await step("创建并进入安装任务", async () => {
    await page.getByRole("button", { name: "下载并安装", exact: true }).click();
    await page.getByRole("link", { name: "查看下载任务", exact: true }).click();
    result.task = new URLSearchParams(
      new URL(page.url()).hash.split("?")[1],
    ).get("task");
    assert.ok(result.task);
  });
  await step("真实安装完成，核对首次启动目标", async () => {
    let stamp = "",
      last = Date.now();
    for (;;) {
      const t = await invoke("status_download", { id: result.task });
      const sig = [
        t.phase,
        t.network_bytes,
        t.execution?.progress?.completed,
      ].join(":");
      if (stamp !== sig) {
        console.log("install", sig);
        stamp = sig;
        last = Date.now();
      }
      if (t.state === "succeeded") {
        result.instance = t.instance_id;
        result.bytes = t.network_bytes;
        break;
      }
      if (!["running", "paused"].includes(t.state))
        throw Error("安装未完成：" + JSON.stringify(t.error ?? t.state));
      if (Date.now() - last > 180000)
        throw Error("安装连续三分钟无阶段、字节或文件进度");
      await sleep(4000);
    }
    await page.getByRole("button", { name: "启动游戏「" + title + "」" }).waitFor();
    const instance = (await invoke("list_instances")).instances.find(
      (i) => i.id === result.instance,
    );
    assert.ok(instance?.installed);
    result.gameDir = instance.game_dir;
    await page.screenshot({
      path: path.join(scratch, "02-ready-to-launch.png"),
    });
  });
  await step("从社区安装兼容的 Mod 并核对收据", async () => {
    await go(
      "download?category=mod&instance=" + encodeURIComponent(result.instance),
    );
    const search = page.getByLabel("搜索模组", { exact: true });
    await search.fill("Sodium");
    await page.getByRole("button", { name: "搜索", exact: true }).click();
    const sodium = page
      .locator(".catalog-row")
      .filter({ hasText: /\bSodium\b/i })
      .first();
    await sodium.click();
    const file = page.locator("button.release-row:not(:disabled)").first();
    await file.click();
    const dialog = page.getByRole("dialog");
    await dialog.getByRole("button", { name: "开始下载", exact: true }).click();
    await page
      .getByRole("button", { name: "核对本次安装" })
      .click({ timeout: 90000 });
    const row = page.getByRole("region", { name: "本次文件核对" });
    await row.waitFor();
    await row
      .getByText("文件大小和摘要与收据一致。", { exact: true })
      .waitFor();
    result.file = await row.locator("strong").innerText();
    const receipts = (
      await invoke("list_installed_resources", { instanceId: result.instance })
    ).receipts;
    const r = receipts.find((r) => r.file_name === result.file);
    assert.equal(r.instance_id, result.instance);
    assert.ok(
      (await fs.stat(path.join(result.gameDir, r.relative_path))).isFile(),
    );
    result.receipt = r.receipt_id;
    await page.screenshot({ path: path.join(scratch, "03-receipt.png") });
    await page.getByRole("button", { name: "收起文件核对" }).click();
    await page.getByRole("button", { name: "打开目标实例" }).click();
    await page.getByRole("tab", { name: "Mod 管理", selected: true }).waitFor();
    await page.getByRole("button", { name: "返回资源详情" }).click();
    await page.getByRole("button", { name: "核对本次安装" }).waitFor();
  });
  console.log("Live installation and receipt verified", dir);
} catch (err) {
  if (page) {
    result.error = String(err);
    result.visible = await page
      .locator("main")
      .innerText()
      .catch(() => "");
    await page
      .screenshot({ path: path.join(dir, "last-screen.png") })
      .catch(() => {});
  }
  await fs.writeFile(
    path.join(dir, "journey.json"),
    JSON.stringify(result, null, 2),
  );
  throw err;
} finally {
  if (browser) await browser.close();
  child.kill();
}
