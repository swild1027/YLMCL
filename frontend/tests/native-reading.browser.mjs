import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { casePage, recordFailure } from "./caseTrace.mjs";

const { chromium } = createRequire(import.meta.url)(process.env.PLAYWRIGHT_MODULE || "playwright");
const browser = await chromium.launch({ executablePath: process.env.BROWSER_EXECUTABLE });
try {
  const page = await casePage(browser, { viewport: { width: 900, height: 640 } });
  page.setDefaultTimeout(7000);
  await page.addInitScript(() => {
    const game = {
      id: "reading-test", name: "山谷 · 联机存档", source: { kind: "local", id: "pack" },
      schema_version: 1, game_dir: "fixture/game", components: [{ id: "minecraft", version: "1.7.10" }],
      installed: true, install_revision: 1, selected: true, identity: { name: "Player", uuid: "test" },
      created_unix_ms: 1, updated_unix_ms: 1,
    };
    const verifying = { attempt_id: "fixture", state: "verifying", expires_in_seconds: 300, interval_seconds: 5 };
    window.__TAURI_INTERNALS__ = {
      transformCallback: () => 1,
      async invoke(command) {
        switch (command) {
          case "list_instances": return { instances: [game], issues: [], selected_instance_id: game.id };
          case "list_accounts": return { accounts: [] };
          case "launcher_state": return { settings: {} };
          case "active_downloads": return { tasks: [] };
          case "suite_info": return { installed: false };
          case "get_version_settings": return { settings: {} };
          case "play_checklist":
            return { format: 1, game: "1.7.10", declared_vanilla: false, loaders: { Forge: "10" },
              mods: [], unknown_files: 229, unknown_components: 0 };
          case "player_tool": return { value: { declarations_satisfied: [], required_changes: [], unknown: [] } };
          case "start_auth": case "auth_status": return verifying;
          case "cancel_auth": return { ...verifying, state: "cancelled" };
          default: throw Error(command);
        }
      },
    };
  });
  await page.goto(process.env.FRONTEND_URL + "/#instances?version=reading-test&tab=overview");
  await page.getByRole("button", { name: /开黑前对个单/ }).click();
  const dialog = page.getByRole("dialog", { name: "开黑前对个单" });
  await dialog.getByText(/229 处文件或目录记录未能读取/).waitFor();
  // Compare resting positions, not a frame of the modal's opening animation.
  await dialog.evaluate(node => Promise.all(node.getAnimations().map(animation => animation.finished)));
  const top = (await dialog.boundingBox()).y;
  await dialog.getByRole("button", { name: "核对入服要求" }).click();
  const field = dialog.getByRole("textbox", { name: "服主发来的入服要求" });
  await field.fill("一段普通的文字");
  await dialog.getByRole("button", { name: "核对这份游戏" }).click();
  await dialog.getByRole("alert").filter({ hasText: "未读到完整的入服声明" }).waitFor();
  assert.equal(await field.getAttribute("aria-invalid"), "true");
  await field.fill(JSON.stringify({ format: 1, source: "operator_declaration", requirements: [] }));
  await dialog.getByRole("button", { name: "核对这份游戏" }).click();
  await dialog.getByText("满足 0 项，不代表已实际连服。").waitFor();
  assert.ok(Math.abs(top - (await dialog.boundingBox()).y) < 2);
  await dialog.getByRole("button", { name: "和朋友对比" }).click();
  assert.equal(await field.isVisible(), false);
  await dialog.getByRole("button", { name: "关闭对话框" }).click();

  await page.getByRole("button", { name: "账号与启动身份" }).click();
  await page.getByRole("button", { name: "添加微软账号" }).click();
  await page.getByRole("heading", { name: "已收到授权，正在确认账号" }).waitFor();
  assert.equal(await page.getByRole("button", { name: "打开微软授权页" }).count(), 0);
  await page.getByRole("button", { name: "关闭对话框" }).click();
  // This route is lazy in both the standalone commit and the integrated native shell.
  await page.route("**/pages/DownloadCenter.tsx*", route => route.abort("failed"));
  await page.getByRole("link", { name: "下载中心", exact: true }).click();
  await page.getByRole("heading", { name: "这个页面没有正常打开" }).waitFor();
  await page.getByRole("link", { name: "返回开始游戏" }).click();
  await page.getByRole("heading", { name: "开始游戏", exact: true }).waitFor();
  console.log("PASS incomplete checklist, anchored dialog, repairable input, authorization handoff and local page recovery");
} catch (error) {
  await recordFailure(browser);
  throw error;
} finally {
  await browser.close();
}
