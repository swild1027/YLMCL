import assert from "node:assert/strict";

// Invoke the production native UI with the same isolated IPC fixture as version management.
export async function verifyModJourney(page) {
  const url = new URL(page.url());
  url.search = "?mod-journey";
  url.hash = "home";
  await page.setViewportSize({width:1180,height:760});
  await page.goto(url.href);
  const home = page.getByRole("region", { name: "当前实例 林间小屋" });
  const figure = page.locator(".native-player-area canvas");
  await figure.waitFor();
  await page.evaluate(() => {
    window.switchCanvas = document.querySelector(".native-player-area canvas");
    window.switchStart = window.calls.length;
    const invoke = window.__TAURI_INTERNALS__.invoke;
    window.__TAURI_INTERNALS__.invoke = async (cmd, args, ...rest) => {
      if (cmd === "get_appearance" && args.target.id === "fabric") {
        await new Promise(resolve => { window.releasePortrait = resolve; });
        return {target:args.target, display_name:"FabricPlayer", model:"slim", source:"default"};
      }
      return invoke(cmd, args, ...rest);
    };
  });
  await page.getByRole("button", { name: /^林间小屋/ }).click();
  await page.waitForFunction(() => typeof window.releasePortrait === "function");
  assert.ok(await figure.evaluate(c => c === window.switchCanvas));
  assert.equal(await page.locator(".native-player-area .player-model__open").count(), 0);
  await page.evaluate(() => window.releasePortrait());
  await page.getByRole("button", { name: "预览玩家 FabricPlayer 的皮肤" }).waitFor();
  assert.ok(await figure.evaluate(c => c === window.switchCanvas));
  const duringSwitch = await page.evaluate(() => window.calls.slice(window.switchStart).map(c => c.command));
  assert.ok(!duringSwitch.includes("list_instances") && !duringSwitch.includes("launcher_state"));
  const directory = process.env.MOD_JOURNEY_SHOTS;
  async function capture(name) {
    if (directory) await page.screenshot({ path: directory + "/" + name + ".png" });
  }
  await page.getByRole("searchbox", { name: "查找实例" }).fill("林间");
  await home.waitFor();
  await capture("01-home");
  const manage = home.getByRole("button", { name: "管理 Mod" });
  await manage.scrollIntoViewIfNeeded();
  const scroll = await page.locator("main").evaluate((el) => el.scrollTop);
  await manage.click();
  await page.getByRole("heading", { name: "林间小屋" }).waitFor();
  const disable = page.getByRole("button", { name: "禁用 Iris", exact: true });
  await disable.waitFor();
  const originalSize = page.viewportSize();
  for (const width of [1140, 900, 390]) {
    await page.setViewportSize({ width, height: 830 });
    const bounds = await disable.evaluate(button => {
      const main = button.closest("main");
      return { content: main.clientWidth, scroll: main.scrollWidth, right: button.parentElement.getBoundingClientRect().right };
    });
    assert.ok(bounds.scroll <= bounds.content + 1 && bounds.right <= width, "Mod description displaced controls at " + width);
  }
  await page.setViewportSize(originalSize);
  await capture("02-mods");
  // A failed disk write must not change the switch or remove a filtered row.
  await page.getByRole("button", { name: "启用 (3)", exact: true }).click();
  await page.evaluate(() => { window.rejectToggle = true; });
  await disable.click();
  await page.getByRole("alert").filter({ hasText: "无法写入" }).waitFor();
  assert.equal(await disable.getAttribute("aria-pressed"), "true");
  await page.evaluate(() => { window.rejectToggle = false; });
  await disable.click();
  await page.getByRole("button", { name: "启用 (2)", exact: true }).waitFor();
  await page.getByText("Iris", { exact: true }).waitFor({ state: "hidden" });
  await page.getByRole("button", { name: "全部 (4)", exact: true }).click();
  const enable = page.getByRole("button", { name: "启用 Iris", exact: true });
  assert.equal(await enable.getAttribute("aria-pressed"), "false");
  await capture("03-disabled");
  await page.getByRole("button", { name: "返回开始游戏" }).click();
  await home.waitFor();
  assert.equal(await page.getByRole("searchbox", { name: "查找实例" }).inputValue(), "林间");
  assert.equal(await page.locator("main").evaluate((el) => el.scrollTop), scroll);
  await capture("04-return");
  await home.getByRole("button", { name: "启动游戏" }).click();
  await page.waitForFunction(() => window.calls.some(c => c.command === "launch_instance"));
  const commands = await page.evaluate(() => window.calls);
  const toggle = commands.filter(c => c.command === "set_local_mod_enabled").at(-1);
  assert.deepEqual(toggle.args.request, { instance_id: "fabric", row_id: "iris", enabled: false });
  assert.deepEqual(commands.filter(c => c.command === "launch_instance").map(c => c.args.instanceId), ["fabric"]);
  console.log("Home → Mod management → disable and return → launch targets the same instance.");
}
