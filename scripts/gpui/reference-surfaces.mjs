// Capture real OLD windows and operate only explicit navigation / test-fixture
// workflows. Enumerating a control never records an interaction with it.
import fs from "node:fs/promises";
import path from "node:path";
import { spawn } from "node:child_process";
import { createRequire } from "node:module";
import { setTimeout as sleep } from "node:timers/promises";
import assert from "node:assert/strict";
const [exe, data, dest, lane] = process.argv.slice(2);
if (
  ![exe, data, dest].every((p) => p && path.isAbsolute(p)) ||
  !["player", "operator"].includes(lane)
)
  throw Error(
    "Expected old EXE, isolated QA data, new output folder, player|operator",
  );
await fs.mkdir(dest); // Never replace a previous record.
const { chromium } = createRequire(
  new URL("../../frontend/package.json", import.meta.url),
)(process.env.PLAYWRIGHT_MODULE || "playwright");
const profile = path.join(dest, "webview");
const child = spawn(
  exe,
  [
    ...(lane === "operator" ? ["--server-console"] : []),
    "--data-dir=" + data,
    "--webview-data-dir=" + profile,
  ],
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
const evidence = { lane, surfaces: {}, actions: [], events: [], failures: [] };
let browser,
  page,
  attempt = "initial";
const btn = (p, n) => p.getByRole("button", { name: n, exact: true });
async function snap(name, scope = page) {
  const controls = await scope
    .locator(
      'button,a[href],select,input:not([type=hidden]),textarea,summary,[contenteditable=true],[role=tab],[role=combobox],[tabindex="0"],canvas',
    )
    .evaluateAll((els) =>
      els
        .filter(
          (e) => e.getClientRects().length && !e.closest("[hidden],[inert]"),
        )
        .map((e) => ({
          tag: e.tagName.toLowerCase(),
          role: e.getAttribute("role") || null,
          type: e.getAttribute("type"),
          name: (
            e.getAttribute("aria-label") ||
            e.title ||
            e.labels?.[0]?.textContent ||
            e.textContent ||
            e.getAttribute("placeholder") ||
            ""
          )
            .trim()
            .replace(/\s+/g, " ")
            .slice(0, 170),
          id: e.id || null,
          disabled: e.matches(":disabled,[aria-disabled=true]"),
          selected:
            e.getAttribute("aria-current") ||
            e.getAttribute("aria-selected") ||
            e.getAttribute("aria-pressed"),
          status: "observed-only",
        })),
    );
  evidence.surfaces[name] = { controls };
  await fs.writeFile(
    path.join(dest, "observations.json"),
    JSON.stringify(evidence, null, 2),
  );
}
async function act(name, work) {
  const previous = attempt;
  attempt = name;
  try {
    await work();
    evidence.actions.push(name);
  } catch (e) {
    evidence.failures.push({ name, error: String(e).slice(0, 1100) });
    console.error(name, String(e).slice(0, 210));
  } finally {
    attempt = previous;
  }
}
async function settled(scope) {
  await sleep(180);
  await scope
    .locator("[role=status].page-skeleton")
    .first()
    .waitFor({ state: "hidden", timeout: 2500 })
    .catch(() => {});
}
try {
  const portFile = path.join(profile, "EBWebView", "DevToolsActivePort");
  let port;
  for (let i = 0; i < 150 && !port; i++) {
    if (child.exitCode !== null) throw Error("Old desktop exited");
    try {
      port = (await fs.readFile(portFile, "utf8")).split(/\r?\n/)[0];
    } catch {}
    if (!port) await sleep(100);
  }
  if (!port) throw Error("Old window did not expose its QA port");
  browser = await chromium.connectOverCDP("http://127.0.0.1:" + port);
  for (let i = 0; i < 100 && !page; i++) {
    page = browser
      .contexts()
      .flatMap((c) => c.pages())
      .find((p) => p.url().includes("tauri.localhost"));
    if (!page) await sleep(80);
  }
  page.setDefaultTimeout(5000);
  // Record trusted events in the product itself, not just automation calls. Do
  // not log text input, paths, clipboard, auth values, or raw keys.
  const ctx = page.context();
  await ctx.exposeBinding("__ylmclQaControl", (_, event) => {
    evidence.events.push({ attempt, ...event });
  });
  const trace = () => {
    if (window.__ylmclQaEventsInstalled) return;
    window.__ylmclQaEventsInstalled = true;
    for (const type of ["click", "change", "input", "keydown"])
      document.addEventListener(
        type,
        (e) => {
          if (!e.isTrusted) return;
          if (
            type === "keydown" &&
            ![
              "Escape",
              "Enter",
              "Tab",
              "ArrowDown",
              "ArrowUp",
              "Home",
              "End",
            ].includes(e.key)
          )
            return;
          const el = e.target.closest?.(
            "button,a[href],select,input,textarea,summary,[role=tab],[role=combobox],[contenteditable=true]",
          );
          if (!el) return;
          void window.__ylmclQaControl({
            type,
            key: type === "keydown" ? e.key : null,
            tag: el.localName,
            role: el.getAttribute("role"),
            name: (
              el.getAttribute("aria-label") ||
              el.title ||
              el.labels?.[0]?.textContent ||
              el.getAttribute("placeholder") ||
              (!el.matches("textarea,input,[contenteditable=true]")
                ? el.textContent
                : "") ||
              ""
            )
              .trim()
              .replace(/\s+/g, " ")
              .slice(0, 120),
          });
        },
        true,
      );
  };
  await ctx.addInitScript(trace);
  for (const f of page.frames()) await f.evaluate(trace);

  if (lane === "operator") {
    const f = page.frameLocator("iframe");
    await f.locator("aside nav button").first().waitFor({ timeout: 20000 });
    await snap("operator.shell");
    const areas = await f
      .locator("aside nav button:visible")
      .evaluateAll((es) => es.map((e) => e.getAttribute("aria-label")));
    for (const area of areas) {
      await act("进入服主分区：" + area, async () => {
        await f
          .getByRole("navigation", { name: "服务器管理" })
          .getByRole("button", { name: area, exact: true })
          .click();
        await settled(f);
        await snap("operator." + area, f);
        for (const tab of await f
          .locator("#section-nav button:visible")
          .allTextContents()) {
          await act(area + " → " + tab, async () => {
            const b = f
              .locator("#section-nav")
              .getByRole("button", { name: tab, exact: true });
            await b.click();
            await b
              .getAttribute("aria-current")
              .then((x) => assert.equal(x, "page"));
            await settled(f);
            await snap("operator." + area + "." + tab, f);
            if (tab === "终端") {
              for (const channel of ["玩家聊天", "警告与报错", "全部日志"])
                await act("终端筛选：" + channel, () =>
                  btn(f, channel).click(),
                );
              const input = f.getByRole("textbox", { name: "查找日志" });
              await act("终端查找与清除", async () => {
                await input.fill("fixture-only");
                assert.equal(await input.inputValue(), "fixture-only");
                await input.fill("");
              });
            }
            if (tab === "世界回退点")
              await act("刷新世界回退点列表", () => btn(f, "刷新").click());
          });
        }
      });
    }
    await act("管理服务器", async () => {
      await f.locator("#library").click();
      await f.getByRole("heading", { name: "我的服务器" }).waitFor();
      await snap("operator.servers", f);
    });
    await act("打开建服向导（不提交）", async () => {
      await f.getByRole("button", { name: /新建服务端/ }).click();
      await f.getByRole("heading", { name: "新建服务端" }).waitFor();
      await snap("operator.creation", f);
      await f.locator("#library").click();
    });
    await act("打开远程面板接入表单（不绑定）", async () => {
      await f.getByRole("button", { name: /连接远程面板/ }).click();
      await settled(f);
      await snap("operator.remote-form", f);
    });
  } else {
    const home = () =>
      page.locator('a[href="#home"][aria-label="开始游戏"]').click();
    const ready = () => page.locator(".launch-scene").waitFor();
    await ready();
    await page.locator(".home-instance-row").first().waitFor();
    await snap("player.home");
    await page.screenshot({ path: path.join(dest, "home.png") });
    const initial = await page
      .locator(".native-home")
      .getAttribute("data-launch-instance");
    await act("查找加载器、无匹配与清除搜索", async () => {
      const input = page.getByRole("searchbox", { name: "查找实例" });
      await input.fill(" Fabric ");
      await page.waitForFunction(() => {
        const rows = [...document.querySelectorAll(".home-instance-row")];
        return (
          rows.length > 0 &&
          rows.every((e) => e.innerText.toLowerCase().includes("fabric"))
        );
      });
      await input.fill("not-a-world");
      await btn(page, "清除搜索").click();
      assert.equal(await input.inputValue(), "");
    });
    await act("管理非当前实例 → 概览 → 首页不换实例", async () => {
      await btn(page, "管理 岛屿建筑").click();
      await page.locator(".version-summary").waitFor();
      await snap("player.instance.overview");
      await btn(page, "返回开始游戏").click();
      await ready();
      assert.equal(
        await page.locator(".native-home").getAttribute("data-launch-instance"),
        initial,
      );
    });
    for (const entry of ["管理实例", "管理 Mod"]) {
      await act(entry + " → 详情标签", async () => {
        await home();
        await ready();
        await btn(page, entry).click();
        await page.locator(".version-summary").waitFor();
        await snap("player.instance." + entry);
        for (const tab of ["概览", "设置", "Mod 管理", "导出"]) {
          const target = page.getByRole("tab", { name: tab, exact: true });
          await target.click();
          assert.equal(await target.getAttribute("aria-selected"), "true");
          await settled(page);
          await snap("player.instance.tab." + tab);
        }
        await home();
      });
    }
    await act("导入整合包 → 取消", async () => {
      await home();
      await btn(page, "导入整合包").click();
      const d = page.getByRole("dialog");
      await d.waitFor();
      await snap("player.import", d);
      await btn(d, "取消").click();
      await d.waitFor({ state: "hidden" });
    });
    for (const category of ["整合包", "模组", "材质包"]) {
      await act("探索" + category + " → 社区目录", async () => {
        await home();
        await page
          .locator(".home-resource-list a")
          .filter({ hasText: category })
          .first()
          .click();
        await page
          .getByRole("heading", { name: category, exact: true })
          .first()
          .waitFor();
        await snap("player.resource." + category);
        await home();
      });
    }
    const nav = page.locator(
      'nav[aria-label="主导航"] a[aria-label],aside a[aria-label="设置"]',
    );
    const names = await nav.evaluateAll((es) =>
      es.map((e) => e.getAttribute("aria-label")),
    );
    for (const name of [...new Set(names)])
      await act("侧栏：" + name, async () => {
        await nav
          .and(page.getByRole("link", { name, exact: true }))
          .first()
          .click();
        await settled(page);
        await snap("player.nav." + name);
        if (name === "设置") {
          for (const part of [
            "游戏默认值",
            "启动器窗口",
            "下载",
            "通知与维护",
            "外观",
          ])
            await act("设置分组：" + part, async () => {
              await page
                .getByRole("link", { name: part, exact: true })
                .last()
                .click();
              await settled(page);
              await snap("player.settings." + part);
            });
        }
        if (name === "下载中心") {
          for (const part of [
            "模组",
            "整合包",
            "光影包",
            "材质包",
            "数据包",
            "下载任务",
            "原版游戏",
          ])
            await act("下载分类：" + part, async () => {
              await page
                .getByRole("link", { name: part, exact: true })
                .last()
                .click();
              await settled(page);
              await snap("player.download." + part);
              if (part === "下载任务") {
                await page
                  .getByRole("link", { name: "返回浏览", exact: true })
                  .click();
                await settled(page);
              }
            });
        }
        if (name === "运行与诊断") {
          for (const button of ["刷新运行状态", "读取最近日志"])
            await act("诊断：" + button, async () => {
              await btn(page, button).click();
              await settled(page);
              await snap("player.diagnostics." + button);
            });
        }
        if (name === "Java 环境")
          await act("打开 Java 下载", async () => {
            await btn(page, "下载 Java").click();
            await settled(page);
            await snap("player.java.download");
          });
      });
    for (const [name, locator] of [
      ["快速前往", btn(page, "快速前往")],
      ["扩展与模块", btn(page, "扩展与模块")],
      ["玩家与账号", btn(page, "账号与启动身份")],
    ])
      await act(name + " → Esc", async () => {
        await home();
        await locator.click();
        const d = page.getByRole("dialog").last();
        await d.waitFor();
        await snap("player.overlay." + name, d);
        await page.keyboard.press("Escape");
        await d.waitFor({ state: "hidden" });
      });
    await act("常驻下载任务", async () => {
      await home();
      await btn(page, "查看下载任务").click();
      await settled(page);
      await snap("player.tasks");
    });
  }
} finally {
  await fs.writeFile(
    path.join(dest, "observations.json"),
    JSON.stringify(evidence, null, 2),
  );
  if (browser) await browser.close();
  if (child.exitCode === null) child.kill();
}
console.log(
  JSON.stringify({
    surfaces: Object.keys(evidence.surfaces),
    actions: evidence.actions,
    failures: evidence.failures,
  }),
);
if (evidence.failures.length) process.exitCode = 1;
