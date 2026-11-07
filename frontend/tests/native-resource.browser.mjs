import { createRequire } from "node:module";
import assert from "node:assert/strict";
import { resolve } from "node:path";
const { chromium } = createRequire(import.meta.url)(
  process.env.PLAYWRIGHT_MODULE || "playwright",
);
const browser = await chromium.launch({
  headless: true,
  executablePath: process.env.BROWSER_EXECUTABLE,
});
try {
  for (const [category, wire, kind] of [
    ["mod", "mod", "mods"],
    ["shader", "shader_pack", "shader_packs"],
    ["resourcepack", "resource_pack", "resource_packs"],
    ["datapack", "data_pack", "data_packs"],
    ["modpack", "modpack", null],
  ]) {
    const page = await browser.newPage();
    page.setDefaultTimeout(10000);
    await page.addInitScript(() => {
      const instance = {
        schema_version: 1,
        id: "instance-a",
        name: "Test instance",
        game_dir: "test-game",
        source: { kind: "official", id: "official" },
        components: [
          { id: "game", version: "1.20.1" },
          { id: "fabric", version: "0.15" },
        ],
        identity: { name: "Miner", uuid: "fixture" },
        install_revision: 1,
        installed: true,
        selected: true,
        created_unix_ms: 0,
        updated_unix_ms: 0,
      };
      const receipt = {
        receipt_id: "receipt",
        instance_id: "instance-a",
        source_id: "modrinth",
        project_id: "project",
        version_id: "v",
        file_id: "file",
        file_name: "content.zip",
        relative_path: "content/content.zip",
        sha1: "0".repeat(40),
        size_bytes: 10,
        game_version: "1.20.1",
        enabled: true,
        installed_unix_ms: 0,
      };
      window.calls = [];
      let receipts = [];
      window.__TAURI_INTERNALS__ = {
        metadata: {
          currentWindow: { label: "main" },
          currentWebview: { label: "main" },
        },
        transformCallback: () => 1,
        convertFileSrc: (p) => p,
        invoke: async (cmd, args) => {
          window.calls.push({ cmd, args });
          if (cmd === "plugin:event|listen") return 1;
          if (cmd === "plugin:event|unlisten") return;
          if (cmd === "list_instance_sessions") return { sessions: [] };
          if (cmd === "list_instances") return { instances: [instance] };
          if (cmd === "list_accounts") return { accounts: [] };
          if (cmd === "get_appearance")
            return {
              target: args.target,
              display_name: "Steve",
              model: "classic",
              source: "default",
            };
          if (cmd === "launcher_state")
            return { isolation_policy: "off", settings: {} };
          if (cmd === "search_resources")
            return {
              category: args.request.category,
              page: { offset: 0, limit: 20, has_more: false },
              items: [
                {
                  source_id: "modrinth",
                  project_id: "project",
                  title: "Real-shaped resource",
                },
              ],
            };
          if (cmd === "list_resource_files")
            return {
              source_id: "modrinth",
              project_id: args.request.project_id,
              game_version: args.request.game_version,
              loader: args.request.loader,
              page: { offset: 0, limit: 100 },
              files: [
                {
                  source_id: "modrinth",
                  project_id: "project",
                  version_id: "v",
                  file_id: "file",
                  file_name: "content.zip",
                  game_versions: ["1.20.1"],
                  checksum: { algorithm: "sha1", value: "0".repeat(40) },
                  availability: "compatibility_unknown",
                  dependencies: [
                    { project_id: "needed", kind: "required" },
                    { project_id: "exclusive", kind: "incompatible" },
                  ],
                },
              ],
            };
          if (cmd === "list_installed_resources") {
            if (args.instanceId !== "instance-a")
              throw Error("wrong list args");
            return { instance_id: "instance-a", receipts };
          }
          if (cmd === "list_resource_worlds") return ["TestWorld"];
          if (cmd === "install_resource_file") {
            receipts = [receipt];
            return { instance_id: "instance-a", receipt, reused: false };
          }
          if (cmd === "set_resource_enabled") {
            receipt.enabled = args.request.enabled;
            return receipt;
          }
          if (cmd === "remove_resource_file") {
            receipts = [];
            return { instance_id: "instance-a", receipts };
          }
          if (cmd === "install_modpack")
            return { instance, managed_files: 1, overrides: 0 };
          if (cmd === "start_instance_install") {
            if (window.calls.filter((c) => c.cmd === cmd).length === 1)
              throw { message: "受控安装失败，保留已创建实例" };
            return { job_id: "pack-job" };
          }
          if (cmd === "status")
            return { job_id: "pack-job", state: "committed" };
          if (cmd === "subscribe_job" || cmd === "unsubscribe_job") return;
          throw Error("unexpected " + cmd);
        },
      };
    });
    await page.goto(
      (process.env.FRONTEND_URL || "http://127.0.0.1:1420") +
        "/#download?category=" +
        category +
        "&instance=instance-a",
    );
    if (category === "modpack")
      await page.getByLabel("游戏版本筛选").fill("1.20.1");
    if (category === "datapack")
      await page
        .getByLabel("目标世界", { exact: true })
        .selectOption("TestWorld");
    await page.getByRole("button", { name: "查看兼容文件" }).click();
    await page.getByRole("radio").check();
    if (process.env.SCREENSHOT_DIR) {
      for (const [width, height] of [
        [1280, 800],
        [900, 620],
      ]) {
        await page.setViewportSize({ width, height });
        await page.screenshot({
          path: resolve(
            process.env.SCREENSHOT_DIR,
            category + "-" + width + ".png",
          ),
        });
      }
      if (category === "mod") {
        await page.setViewportSize({ width: 1280, height: 800 });
        await page.goto(
          (process.env.FRONTEND_URL || "http://127.0.0.1:1420") + "/#home",
        );
        await page
          .getByRole("heading", { name: "开始游戏", exact: true })
          .waitFor();
        await page.screenshot({
          path: resolve(process.env.SCREENSHOT_DIR, "home-1280.png"),
        });
        await page.evaluate(
          () => (document.documentElement.dataset.theme = "light"),
        );
        await page.screenshot({
          path: resolve(process.env.SCREENSHOT_DIR, "home-light-1280.png"),
          animations: "disabled",
        });
        await page.evaluate(
          () => (document.documentElement.dataset.theme = "dark"),
        );
        await page.goBack();
        await page.getByRole("button", { name: "查看兼容文件" }).click();
        await page.getByRole("radio").check();
      }
    }
    await page.getByText("必需依赖：needed").waitFor();
    await page
      .getByRole("button", {
        name: category === "modpack" ? "下载整合包并安装" : "安装所选文件",
        exact: true,
      })
      .click();
    if (category === "modpack") {
      await page
        .getByRole("alert")
        .filter({ hasText: "受控安装失败，保留已创建实例" })
        .waitFor();
      await page
        .getByRole("button", { name: "下载整合包并安装", exact: true })
        .click();
      await page.waitForFunction(
        () =>
          window.calls.filter((c) => c.cmd === "start_instance_install")
            .length === 2,
      );
      assert.equal(
        await page.evaluate(
          () => window.calls.filter((c) => c.cmd === "install_modpack").length,
        ),
        1,
      );
      const request = await page.evaluate(
        () =>
          window.calls.find((c) => c.cmd === "install_modpack").args.request,
      );
      assert.equal(request.game_version, undefined);
      assert.equal(request.loader, undefined);
      assert.equal(request.file_id, "file");
    } else {
      await page.getByText("安装完成，已记录受管文件。").waitFor();
      const request = await page.evaluate(
        () =>
          window.calls.find((c) => c.cmd === "install_resource_file").args
            .request,
      );
      assert.equal(request.target.kind, kind);
      assert.equal(request.target.instance_id, "instance-a");
      assert.equal(request.expected_sha1, "0".repeat(40));
      if (kind === "data_packs")
        assert.equal(request.target.world_id, "TestWorld");
      await page.getByRole("button", { name: "停用", exact: true }).click();
      await page.getByRole("button", { name: "启用", exact: true }).waitFor();
      await page.getByRole("button", { name: "移除", exact: true }).click();
      await page
        .getByRole("button", { name: "移除", exact: true })
        .waitFor({ state: "detached" });
    }
    const query = await page.evaluate(
      () => window.calls.find((c) => c.cmd === "search_resources").args.request,
    );
    assert.equal(query.category, wire);
    await page.close();
  }
  console.log(
    "PASS: all five resource routes, exact targets, pack import-to-install, receipt toggle/remove",
  );
} finally {
  await browser.close();
}
