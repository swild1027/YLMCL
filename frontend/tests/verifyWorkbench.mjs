import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
export async function verifyWorkbench(page) {
  const go = (hash) =>
    page.evaluate((hash) => {
      location.hash = hash;
    }, hash);
  const b = (name) => page.getByRole("button", { name, exact: true });
  const fold = (name) =>
    page.locator("summary").filter({ hasText: name }).click();
  const u = new URL(page.url());
  u.search = "?workbench";
  u.hash = "settings?section=appearance";
  await page.goto(u.href);
  await fold("背景图片库");
  await page
    .locator('.personalization input[type=file][accept^="image/png"]')
    .setInputFiles(
      fileURLToPath(new URL("../src/assets/covers/Grass.png", import.meta.url)),
    );
  const crop = page.getByRole("dialog", { name: "首页取景" });
  await crop.waitFor();
  await crop.getByRole("slider", { name: /水平取景/ }).fill("26");
  await crop.getByRole("button", { name: "应用到首页" }).click();
  await go("home");
  await page.waitForFunction(() =>
    document
      .querySelector(".launch-scene .scene-picture")
      ?.src.startsWith("blob:"),
  );
  await page.reload();
  await page.waitForFunction(() =>
    document
      .querySelector(".launch-scene .scene-picture")
      ?.style.objectPosition.startsWith("26%"),
  );
  await go("settings?section=appearance");
  await b("恢复山谷").click();
  await fold("标题栏与导航");
  await page.getByLabel("标题栏文字").fill("我的工作台");
  await page
    .getByRole("checkbox", { name: "Java 环境", exact: true })
    .uncheck();
  assert.equal(
    await page
      .getByRole("navigation", { name: "主导航" })
      .getByRole("link", { name: "Java 环境" })
      .count(),
    0,
  );
  await page.keyboard.press("F12");
  await page.getByRole("link", { name: "Java 环境", exact: true }).waitFor();
  await fold("主页内容");
  const layout = {
    format: "ylmcl-home/1",
    layout: {
      note: "只留当前游戏",
      library: false,
      resources: false,
      order: "library",
    },
  };
  await page
    .locator('.personalization input[accept="application/json,.json"]')
    .setInputFiles({
      name: "home.json",
      mimeType: "application/json",
      buffer: Buffer.from(JSON.stringify(layout)),
    });
  await page.getByText("已应用本地布局。", { exact: true }).waitFor();
  await go("home");
  await page.getByText("只留当前游戏", { exact: true }).waitFor();
  assert.equal(await page.getByRole("region", { name: "我的实例" }).count(), 0);
  await go("settings?section=appearance");
  await fold("主页内容");
  await page.getByLabel("布局订阅地址").fill("https://fixtures.invalid/home");
  await b("读取并应用订阅").click();
  await page.getByText("订阅布局已应用。").waitFor();
  await go("home");
  await page.getByText("订阅营地", { exact: true }).waitFor();
  await go("settings?section=sources");
  await page.getByLabel("新下载文件命名").selectOption("suffix");
  await page.getByText("sodium-0.5.11 [钠].jar", { exact: true }).waitFor();
  await fold("Mod 列表显示");
  await page.getByLabel("主标题").selectOption("file");
  await go("instances?version=fabric&tab=mods");
  await page.getByRole("heading", { name: "已安装的 Mod" }).waitFor();
  await go("settings?section=maintenance");
  await page.getByRole("checkbox", { name: "Minecraft 正式版" }).check();
  await b("检查已选订阅").click();
  await page.getByText("Minecraft 正式版 · 1.21.1", { exact: true }).waitFor();
  await page
    .getByLabel("发行者通知源")
    .fill("https://fixtures.invalid/notices");
  await b("保存通知源").click();
  await page.getByRole("checkbox", { name: "启动器新版" }).check();
  await page.getByLabel("启动器公告").selectOption("important");
  await b("检查已选订阅").click();
  await page.getByText("重要维护", { exact: true }).waitFor();
  await page.getByText("启动器有新版 · 0.3.0", { exact: true }).waitFor();
  assert.equal(await page.getByText("普通消息", { exact: true }).count(), 0);
  await fold("迁移设置");
  await b("导出设置").click();
  await page.getByText("已导出设置。").waitFor();
  const backup = await page.evaluate(() => JSON.parse(window.workbenchExport));
  assert.equal(backup.workspace.title, "我的工作台");
  assert.equal(backup.workspace.feed, "");
  assert.ok(!("pre_launch_command" in backup.game));
  backup.workspace.title = "从备份恢复";
  backup.game.transfers.download.target_dir = "Z:/not-on-this-machine";
  backup.workspace.pictures = [{ id: "missing", name: "旧电脑.png" }];
  await page.locator(".bench-maintenance input[type=file]").setInputFiles({
    name: "restore.json",
    mimeType: "application/json",
    buffer: Buffer.from(JSON.stringify(backup)),
  });
  const preview = page.getByRole("dialog", { name: "预览设置迁移" });
  await preview.getByText(/保留本机安装位置/).waitFor();
  await preview.getByText(/旧电脑.png/).waitFor();
  await preview.getByRole("button", { name: "应用这份偏好" }).click();
  await page
    .locator(".breadcrumb")
    .getByText(/从备份恢复/)
    .waitFor()
    .catch(async () =>
      assert.match(await page.locator(".breadcrumb").innerText(), /从备份恢复/),
    );
  assert.equal(
    await page.evaluate(
      () => window.workbenchRestored.transfers.download.target_dir ?? null,
    ),
    null,
  );
  await fold("分组恢复默认");
  await b("社区资源").click();
  await page
    .getByRole("dialog")
    .getByRole("button", { name: "恢复本组默认" })
    .click();
  await go("settings?section=sources");
  assert.equal(
    await page.getByLabel("新下载文件命名").inputValue(),
    "original",
  );
  console.log(
    "Workbench: photo crop and reload, fallback, navigation escape, layout source, resource policy, notices, transfer preview and group reset passed.",
  );
}
