import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { casePage, recordFailure } from "./caseTrace.mjs";
const { chromium } = createRequire(import.meta.url)(
  process.env.PLAYWRIGHT_MODULE || "playwright",
);
const browser = await chromium.launch({
  executablePath: process.env.BROWSER_EXECUTABLE,
});
try {
  const page = await casePage(browser);
  const icon = "https://cdn.modrinth.com/data/fixture/icon.png";
  await page.route(icon, (route) =>
    route.fulfill({
      contentType: "image/png",
      body: Buffer.from(
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+j4TcAAAAASUVORK5CYII=",
        "base64",
      ),
    }),
  );
  await page.addInitScript(
    ({ icon }) => {
      const instance = {
        id: "pack-art-test",
        name: "River Edition",
        source: { kind: "local", id: "fixture" },
        schema_version: 1,
        game_dir: "fixture/game",
        components: [{ id: "game", version: "1.20.1" }],
        installed: true,
        install_revision: 1,
        selected: true,
        identity: { name: "Player", uuid: "test" },
        created_unix_ms: 1,
        updated_unix_ms: 1,
      };
      window.__TAURI_INTERNALS__ = {
        transformCallback: () => 1,
        async invoke(cmd, { request } = {}) {
          switch (cmd) {
            case "list_instances":
              return {
                instances: [instance],
                issues: [],
                selected_instance_id: instance.id,
              };
            case "get_version_cover":
              return { kind: "vanilla" };
            case "list_accounts":
              return { accounts: [] };
            case "launcher_state":
              return { settings: {} };
            case "suite_info":
              return { installed: false };
            case "active_downloads":
              return { tasks: [] };
            case "search_resources":
              return {
                category: request.category,
                page: { offset: 0, limit: 20, has_more: false },
                items: [
                  {
                    source_id: "modrinth-v2",
                    project_id: "public-pack",
                    title: "River Edition",
                    icon_url: icon,
                    game_versions: ["1.20.1"],
                  },
                ],
              };
            default:
              throw Error(cmd);
          }
        },
      };
    },
    { icon },
  );
  await page.goto(process.env.FRONTEND_URL + "/#download?category=modpack");
  await page
    .locator('.catalog-row img[src="' + icon + '"]')
    .first()
    .waitFor();
  await page.getByRole("link", { name: "开始游戏", exact: true }).click();
  const art = page.locator('.launch-scene img[src="' + icon + '"]');
  await art.waitFor();
  await page.reload();
  await art.waitFor();
  await page.waitForFunction(
    (url) =>
      [...document.querySelectorAll(".launch-scene img")].some(
        (i) => i.src === url && i.naturalWidth > 0,
      ),
    icon,
  );
  assert.match(await art.getAttribute("title"), /不代表已验证安装来源/);
  console.log(
    "PASS same catalog image reused by a legacy instance, including after reload",
  );
} catch (e) {
  await recordFailure(browser);
  throw e;
} finally {
  await browser.close();
}
