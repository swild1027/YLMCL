// Real Tauri/WebView Java interactions. The caller supplies two explicitly
// seeded QA instances and a disposable runtime. Deletion is preview-only.
import fs from "node:fs/promises";
import path from "node:path";
import { spawn, execFile } from "node:child_process";
import { createRequire } from "node:module";
import { promisify } from "node:util";
import { setTimeout as sleep } from "node:timers/promises";
import { fileURLToPath } from "node:url";
import assert from "node:assert/strict";
const [exe, data, dest, fixture] = process.argv.slice(2);
if (![exe, data, dest, fixture].every((x) => x && path.isAbsolute(x)))
  throw Error(
    "Expected old desktop, isolated data, new output, disposable java.exe (absolute paths)",
  );
await fs.mkdir(dest);
const require = createRequire(
  new URL("../../frontend/package.json", import.meta.url),
);
const { chromium } = require("playwright");
const profile = path.join(dest, "profile");
const old = spawn(
  exe,
  ["--data-dir=" + data, "--webview-data-dir=" + profile],
  {
    windowsHide: true,
    stdio: "ignore",
    env: {
      ...process.env,
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:
        "--remote-debugging-port=0 --remote-debugging-address=127.0.0.1",
    },
  },
);
const facts = { steps: [], states: {} };
let browser, page;
async function state(key, scope) {
  const s = scope ?? page.locator(".java-layout");
  facts.states[key] = await s.evaluate((e) => ({
    text: e.innerText.slice(0, 6000),
    controls: [...e.querySelectorAll("button,a,input,select,summary")]
      .filter((n) => n.checkVisibility())
      .map((n) => ({
        tag: n.tagName,
        label:
          n.getAttribute("aria-label") ||
          n.title ||
          n.labels?.[0]?.innerText.slice(0, 48) ||
          n.innerText.slice(0, 80),
        disabled: n.disabled ?? false,
      })),
  }));
  await page.screenshot({ path: path.join(dest, key + ".png") });
}
try {
  let port;
  for (let i = 0; i < 160 && !port; i++) {
    if (old.exitCode !== null) throw Error("desktop exited");
    try {
      port = (
        await fs.readFile(
          path.join(profile, "EBWebView/DevToolsActivePort"),
          "utf8",
        )
      ).split(/\r?\n/)[0];
    } catch {}
    if (!port) await sleep(120);
  }
  browser = await chromium.connectOverCDP("http://127.0.0.1:" + port);
  for (let i = 0; i < 90 && !page; i++) {
    page = browser
      .contexts()
      .flatMap((x) => x.pages())
      .find((p) => p.url().includes("tauri.localhost"));
    if (!page) await sleep(100);
  }
  page.setDefaultTimeout(16000);
  const b = (n, where = page) =>
    where.getByRole("button", { name: n, exact: true });
  const java = () =>
    page.getByRole("link", { name: "Java 环境", exact: true }).click();
  await java();
  await page
    .locator(".java-row,.java-empty,.java-read-error")
    .first()
    .waitFor();
  await b("重新扫描").click();
  await page
    .locator(".java-feedback")
    .filter({ hasText: "个可用环境" })
    .waitFor({ timeout: 45000 });
  await state("inventory");
  facts.steps.push("真实重新扫描及运行库清单");
  await b("添加 Java").click();
  await promisify(execFile)("pwsh", [
    "-NoProfile",
    "-File",
    fileURLToPath(new URL("complete-file-picker.ps1", import.meta.url)),
    "-OwnerPid",
    String(old.pid),
    "-File",
    fixture,
  ]);
  await page.getByText("已添加 Java。", { exact: true }).waitFor();
  facts.steps.push("系统文件选择器添加一次性 Java");
  const target = page.getByRole("combobox", {
    name: "林间生存 · Java 验收 的 Java",
    exact: true,
  });
  const choices = await target
    .locator("option")
    .evaluateAll((opts) =>
      opts.map((o) => ({ path: o.value, name: o.textContent })),
    );
  const normalized = (s) =>
    s
      .replace(/^\\\\\?\\/, "")
      .replaceAll("/", "\\")
      .toLowerCase();
  const exact = choices.find((o) => normalized(o.path) === normalized(fixture));
  assert(exact);
  await target.selectOption(exact.path);
  await page.getByText("已更新实例的 Java。", { exact: true }).waitFor();
  assert.equal(await target.inputValue(), exact.path);
  facts.steps.push("稳定实例 ID 固定到一次性运行库");
  const runtime = page
    .locator(".java-row")
    .filter({
      has: page
        .locator(".java-runtime-path")
        .filter({
          hasText: path.basename(path.dirname(path.dirname(fixture))),
        }),
    });
  assert.equal(await runtime.count(), 1);
  await runtime.getByRole("button", { name: /删除 Java/ }).click();
  const dialog = page.getByRole("dialog");
  await dialog.waitFor();
  assert((await dialog.innerText()).includes("林间生存 · Java 验收"));
  await state("delete-bound-instance", dialog);
  await b("取消", dialog).click();
  await fs.access(fixture);
  facts.steps.push("查看删除根和受影响实例、取消不删文件");
  await target.selectOption("");
  await page.waitForFunction(
    () =>
      document.querySelector(
        'select[aria-label="林间生存 · Java 验收 的 Java"]',
      )?.value === "",
  );
  await page
    .locator(".java-instance-name")
    .filter({ hasText: "林间生存 · Java 验收" })
    .click();
  await page.getByRole("tab", { name: "设置", exact: true }).waitFor();
  facts.steps.push("清除实例覆盖；实例名进入设置标签");
  await java();
  await b("下载 Java").click();
  const major = page.getByRole("combobox", { name: "主版本", exact: true });
  await major.selectOption("8");
  await page.locator(".java-advanced summary").click();
  const type = page.locator(".java-advanced select").nth(0),
    channel = page.locator(".java-advanced select").nth(1);
  await type.selectOption("jdk");
  await channel.selectOption("test");
  await state("catalog-pending-or-result");
  await channel.selectOption("stable");
  await type.selectOption("auto");
  await page
    .locator(
      ".java-catalog-result,.java-catalog-problem,.java-catalog .java-feedback",
    )
    .first()
    .waitFor({ timeout: 65000 });
  await state("catalog");
  const release = page.getByRole("combobox", { name: "具体版本", exact: true });
  if (await release.isEnabled()) {
    const vals = await release
      .locator("option")
      .evaluateAll((os) => os.map((o) => o.value));
    if (vals.length > 1) await release.selectOption(vals[1]);
    facts.steps.push("真实目录具体发行选择");
  }
  facts.steps.push("展开与定位下载、高级包类型与稳定/测试渠道");
} finally {
  await fs.writeFile(
    path.join(dest, "observations.json"),
    JSON.stringify(facts, null, 2),
  );
  if (browser) await browser.close();
  if (old.exitCode == null) old.kill();
}
console.log(facts.steps);
