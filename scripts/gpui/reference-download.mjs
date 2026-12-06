// Read-only browsing and reversible UI actions in a brand new OLD launcher profile.
// A timeout is an unverified branch, not proof of an empty result.
import fs from "node:fs/promises";
import path from "node:path";
import { spawn } from "node:child_process";
import { createRequire } from "node:module";
import { setTimeout as sleep } from "node:timers/promises";
const [exe, parent] = process.argv.slice(2);
if (![exe, parent].every((v) => v && path.isAbsolute(v)))
  throw Error("Pass old desktop executable and scratch directory.");
const dir = await fs.mkdtemp(path.join(parent, "reference-download-")),
  profile = path.join(dir, "webview");
const { chromium } = createRequire(
  new URL("../../frontend/package.json", import.meta.url),
)("playwright");
const child = spawn(
  exe,
  ["--data-dir=" + path.join(dir, "data"), "--webview-data-dir=" + profile],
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
let browser;
const evidence = [],
  packets = [];
let branch = "启动";
const commands = new Set([
  "list_game_catalog",
  "query_component_catalog",
  "list_versions",
  "resource_bookmarks",
  "set_resource_bookmark",
  "list_resource_worlds",
  "list_resource_files",
  "list_installed_resources",
  "search_resources",
  "active_downloads",
  "download_history",
  "list_java",
  "list_instances",
  "download_status",
]);

try {
  let port;
  for (let i = 0; i < 180 && !port; ++i) {
    try {
      port = (
        await fs.readFile(
          path.join(profile, "EBWebView/DevToolsActivePort"),
          "utf8",
        )
      ).split(/\s/)[0];
    } catch {}
    if (!port) await sleep(100);
  }
  browser = await chromium.connectOverCDP("http://127.0.0.1:" + port);
  let p;
  for (let i = 0; i < 100 && !p; i++) {
    p = browser
      .contexts()
      .flatMap((c) => c.pages())
      .find((t) => t.url().includes("tauri.localhost"));
    if (!p) await sleep(100);
  }
  if (!p) throw Error("No launcher WebView");
  p.setDefaultTimeout(18000);
  // Passive observation of the WebView transport; never store body values or URLs.
  p.on("request", (r) => {
    const u = new URL(r.url());
    const cmd = decodeURIComponent(u.pathname.slice(1));
    if (u.hostname !== "ipc.localhost" || !commands.has(cmd)) return;
    const route = branch;
    let keys = [],
      requestKeys = [];
    try {
      const dto = r.postDataJSON();
      if (dto && typeof dto === "object") {
        keys = Object.keys(dto);
        if (dto.request && typeof dto.request === "object")
          requestKeys = Object.keys(dto.request);
      }
    } catch {
      /* transport may use a non-JSON body */
    }
    packets.push({ branch: route, cmd, keys, requestKeys });
  });
  await p.locator(".sidebar").getByRole("link", { name: "下载中心" }).click();
  const nav = p.getByRole("navigation", { name: "下载分类" });
  const dialog = () => p.getByRole("dialog").last();
  async function visit(label, action) {
    branch = label;
    try {
      const observation = await action();
      evidence.push({ branch, ok: true, observation });
    } catch (e) {
      evidence.push({
        branch,
        ok: false,
        error: String(e.message).slice(0, 330),
      });
      await p.keyboard.press("Escape").catch(() => {});
    }
    await fs.writeFile(
      path.join(dir, "walk.json"),
      JSON.stringify(evidence, null, 2),
    );
  }
  await visit("分类与手动创建 / 运行身份与 Java", async () => {
    await p.getByRole("button", { name: "手动创建实例" }).click();
    await dialog().locator("summary").click();
    const labels = await dialog().locator("label").allInnerTexts();
    await p.keyboard.press("Escape");
    return labels;
  });
  await visit("原版游戏 / 搜索 / 组件 / 高级选项 / 原位返回", async () => {
    const inp = p.getByRole("searchbox", { name: "搜索游戏版本" });
    await inp.fill("1.20.1");
    await p
      .locator(".game-search-results button")
      .filter({ has: p.getByText("1.20.1", { exact: true }) })
      .first()
      .click();
    await p.locator(".acquisition-advanced summary").click();
    for (const g of await p.locator(".component-group summary").all()) {
      await g.click();
      await g.click();
    }
    await p.getByRole("button", { name: "返回游戏版本列表" }).click();
    const kept = await inp.inputValue();
    await inp.fill("");
    const groups = [];
    for (const g of await p
      .locator(".game-catalog-list details summary")
      .all()) {
      groups.push(await g.innerText());
      await g.click();
      await g.click();
    }
    return { kept, groups };
  });
  for (const name of ["模组", "整合包", "光影包", "材质包", "数据包"]) {
    await nav.getByRole("link", { name, exact: true }).click();
    await visit(name + " / 收藏和管理入口", async () => {
      await p.getByRole("button", { name: "想试试", exact: true }).click();
      const a = await dialog().innerText();
      await p.keyboard.press("Escape");
      await p
        .getByRole("button", {
          name: name === "整合包" ? "导入本地整合包" : "已安装资源",
          exact: true,
        })
        .click();
      const b = await dialog().innerText();
      await p.keyboard.press("Escape");
      return [a, b];
    });
    await visit(
      name + " / 来源 / 项目 / 发行文件 / 确认取消 / 返回",
      async () => {
        const pane = p.locator(".community-catalog:visible");
        await pane
          .locator(".catalog-source select")
          .selectOption("modrinth-v2");
        const hit = pane.locator("button.catalog-row").first();
        await hit.waitFor();
        const chosen = await hit.innerText();
        await hit.click();
        const file = pane.locator("button.release-row").first();
        await file.waitFor();
        const offered = await file.innerText();
        await file.click();
        const confirm = await dialog().innerText();
        await p.keyboard.press("Escape");
        await pane.locator("button.catalog-back").first().click();
        return { chosen, offered, confirm };
      },
    );
  }
  await visit("下载任务 / 从链接下载 / 完整性 / 返回原分类", async () => {
    await nav.getByRole("link", { name: "下载任务" }).click();
    await p.getByRole("button", { name: "从链接下载" }).click();
    await dialog().locator("summary").click();
    const a = await dialog().innerText();
    await p.keyboard.press("Escape");
    await p.getByRole("link", { name: "返回浏览" }).click();
    return [a, await nav.locator("[aria-current=page]").innerText()];
  });
  console.log(
    JSON.stringify({
      dir,
      observedRpc: packets.length,
      visited: evidence.length,
      unverified: evidence.filter((e) => !e.ok).map((e) => e.branch),
    }),
  );
  if (evidence.some((e) => !e.ok)) process.exitCode = 1;
} finally {
  await fs.writeFile(
    path.join(dir, "ipc-observed.json"),
    JSON.stringify(packets, null, 2) + "\n",
  );
  if (browser) await browser.close();
  child.kill();
}
