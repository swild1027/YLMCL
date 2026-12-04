// Real native UI with controlled registered identities and credential-free public skin fixtures.
import { chromium } from "playwright";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const browser = await chromium.launch({
  executablePath: process.env.BROWSER_EXECUTABLE,
  headless: true,
  args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader"],
});
try {
  const page = await browser.newPage({
    viewport: { width: 1120, height: 820 },
  });
  page.setDefaultTimeout(9000);
  const sample = process.env.YLMCL_SKIN_TEST_EVIDENCE;
  const bytes = await Promise.all(
    ["Mojang", "LittleSkin"].map((n, i) =>
      readFile(
        sample
          ? path.join(sample, n + ".png")
          : new URL(
              "../public/minecraft/" + (i ? "alex" : "steve") + ".png",
              import.meta.url,
            ),
      ),
    ),
  );
  const uploaded = await readFile(
    new URL("../public/minecraft/alex.png", import.meta.url),
  );
  await page.route("http://raster.localhost/**", (r) =>
    r.fulfill({
      body: r.request().url().endsWith("c".repeat(40))
        ? uploaded
        : bytes[r.request().url().endsWith("b".repeat(40)) ? 1 : 0],
      contentType: "image/png",
      headers: { "Access-Control-Allow-Origin": "*" },
    }),
  );
  await page.addInitScript(
    ({ legacy, sample }) => {
      const cold = sessionStorage.getItem("coldSkin");
      let selected = cold ? "msa-test" : "littleskin-test";
      const accounts = ["msa-test", "littleskin-test"].map((account_id, i) => ({
        account_id,
        player_name: "SameName",
        player_uuid: "0".repeat(31) + i,
        needs_reauth: false,
      }));
      const list = () => ({ accounts, selected_account_id: selected });
      window.skinCalls = [];
    let retainHistory = true;
      const assigned = new Map();
      window.__TAURI_INTERNALS__ = {
        transformCallback: () => 1,
        convertFileSrc: (p) => p,
        invoke: async (cmd, args, opts) => {
          if (cmd === "list_accounts") return list();
          if (cmd === "create_offline_account") {
            selected = "offline-" + args.name;
            accounts.push({
              account_id: selected,
              player_name: args.name,
              player_uuid: "0".repeat(31) + accounts.length,
              needs_reauth: false,
            });
            return list();
          }
          if (cmd === "remove_account") {
            const id = args.request.account_id;
            accounts.splice(
              accounts.findIndex((a) => a.account_id === id),
              1,
            );
            if (selected === id) selected = "";
            return list();
          }
          if (cmd === "select_account") {
            selected = args.request.account_id;
            return list();
          }
          if (cmd === "clear_account_selection") {
            selected = "";
            return list();
          }
          if (cmd === "list_instances") return { instances: [] };
          if (cmd === "launcher_state")
            return { isolation_policy: "off", settings: {} };
          if (cmd === "list_version_pools") return { pools: [] };
          if (cmd === "suite_info") return { installed: false };
          if (cmd === "skin_history_retention") return retainHistory;
          if (cmd === "set_skin_history_retention") {
            retainHistory = args.enabled;
            window.skinCalls.push({cmd,enabled:args.enabled});
            return;
          }
          if (cmd === "open_skin_history") {
            window.skinCalls.push({cmd});
            return;
          }
          if (cmd === "get_cached_account_skin") {
            return cold === "cached" && args.accountId === "msa-test"
              ? {
                  target: { kind: "account", id: "msa-test" },
                  display_name: "SameName",
                  source: "account",
                  model: "slim",
                  image_digest: "c".repeat(40),
                }
              : null;
          }
          if (cmd === "get_account_skin") {
            window.skinCalls.push({ cmd, id: args.accountId });
            if (cold)
              await new Promise((resolve) => {
                window.releaseProfile = resolve;
              });
            if (window.profileFails) throw Error("皮肤服务暂时不可用");
            const little = args.accountId === "littleskin-test";
            return {
              display_name: "SameName",
              target: { kind: "account", id: args.accountId },
              model: little && !sample ? "slim" : "classic",
              legacy: legacy[little ? 1 : 0],
              source: "account",
              image_digest: (little ? "b" : "a").repeat(40),
            };
          }
          if (cmd === "get_appearance") {
            window.skinCalls.push({ cmd, ...args });
            const offline = assigned.get(args.target.id || "instance-default");
            return {
              display_name:
                accounts.find((a) => a.account_id === args.target.id)
                  ?.player_name || "Player",
              target: args.target,
              model: args.preview ? "slim" : "classic",
              source: "default",
              default_uuid:
                !args.preview && !offline
                  ? (accounts.find((a) => a.account_id === args.target.id)
                      ?.player_uuid ?? "00000000-0000-0000-0000-000000000001")
                  : undefined,
              ...(!args.preview ? offline : {}),
            };
          }
          if (cmd === "update_appearance") {
            const target = JSON.parse(
              decodeURIComponent(opts.headers["x-appearance"]),
            ).target;
            window.skinCalls.push({
              cmd,
              target,
              preview: opts.headers["x-preview"],
            });
            const offline = { image_digest: "c".repeat(40), source: "local" };
            assigned.set(target.id || "instance-default", offline);
            return {
              target,
              display_name: "Player",
              model: "classic",
              ...offline,
            };
          }
          if (cmd === "plugin:opener|open_url") {
            window.skinCalls.push({ cmd, url: args.url });
            return;
          }
          return null;
        },
      };
    },
    {
      legacy: bytes.map((b) => b.readUInt32BE(16) === 2 * b.readUInt32BE(20)),
      sample: !!sample,
    },
  );
  await page.goto(process.env.FRONTEND_URL || "http://127.0.0.1:15349");
  const clothes = () => page.locator(".native-player-identity").click();
  const close = () => page.getByRole("button", { name: "关闭对话框" }).click();
  const toggle = page.getByRole("checkbox", {
    name: "仅在启动器中覆盖人物预览",
  });
  const sideFace = page.locator(".native-player-identity .skin-probe");
  await page.waitForFunction(
    () =>
      document
        .querySelector(".native-player-identity")
        ?.innerText.includes("SameName") &&
      document.querySelector(".native-player-identity .skin-probe")
        ?.naturalWidth > 0,
  );
  const actualLittle = await sideFace.getAttribute("src");
  await clothes();
  await page.getByText("皮肤历史", { exact: true }).click();
  const retention = page.getByRole("checkbox", {name:"保留已同步的历史皮肤"});
  await retention.click();
  await page.waitForFunction(() => window.skinCalls.some(
    c => c.cmd === "set_skin_history_retention" && c.enabled === false
  ));
  assert.equal(await retention.isChecked(), false);
  await page.getByRole("button",{name:"打开历史皮肤文件夹"}).click();
  await page.waitForFunction(()=>window.skinCalls.some(c=>c.cmd==="open_skin_history"));
  assert.deepEqual(await page.evaluate(()=>window.skinCalls.filter(
    c=>c.cmd==="set_skin_history_retention"
  ).map(c=>c.enabled)),[false]);
  await page.getByText("皮肤历史", { exact: true }).click();
  const little = page.getByRole("button", {
    name: "更换皮肤 · LittleSkin 衣柜",
  });
  await little.click();
  await page.waitForFunction(() =>
    window.skinCalls.some((c) => c.url === "https://littleskin.cn/user/closet"),
  );
  await page.getByText("预览与导入选项", {exact:true}).click();
  assert.equal(await toggle.isChecked(), false);
  await toggle.check();
  await page.getByText("默认 Alex", { exact: true }).waitFor();
  await page.getByRole("button", { name: "账号管理", exact: true }).click();
  const rows = page.locator(".native-account-select");
  const littleRow = rows.filter({ hasText: "LittleSkin" });
  const msaRow = rows.filter({ hasText: "微软正版" });
  const littleFace = littleRow.locator("img");
  await littleFace.waitFor({ state: "attached" });
  assert.equal(await littleFace.getAttribute("src"), actualLittle);
  const msaFace = msaRow.locator("img");
  await msaFace.waitFor({ state: "attached" });
  const msaSrc = await msaFace.getAttribute("src");
  if (bytes[0].readUInt32BE(16) === 2 * bytes[0].readUInt32BE(20))
    assert.match(msaSrc, /^data:image\/png;base64,/);
  else assert.equal(msaSrc, "http://raster.localhost/" + "a".repeat(40));
  assert.notEqual(actualLittle, msaSrc);
  if (sample)
    await page.screenshot({
      animations: "disabled",
      path: path.join(sample, "账号头像.png"),
    });
  await msaRow.click();
  await close();
  await clothes();
  await page.getByText("预览与导入选项", {exact:true}).click();
  assert.equal(await toggle.isChecked(), false);
  await page.getByRole("button", { name: "更换皮肤 · Minecraft 官网" }).click();
  await page.waitForFunction(() =>
    window.skinCalls.some(
      (c) => c.url === "https://www.minecraft.net/msaprofile/mygames/editskin",
    ),
  );
  await page.getByRole("button", { name: "账号管理", exact: true }).click();
  await littleRow.click();
  await close();
  await clothes();
  await page.getByText("预览与导入选项", {exact:true}).click();
  assert.equal(await toggle.isChecked(), true);
  await toggle.uncheck();
  await page.getByText("账号当前穿戴的皮肤", { exact: true }).waitFor();
  if (sample)
    await page.screenshot({
      animations: "disabled",
      path: path.join(sample, "LittleSkin外观.png"),
    });
  await toggle.check();
  await page.evaluate(() => {
    window.profileFails = true;
  });
  await toggle.uncheck();
  await page.getByText("尚未取得皮肤", { exact: true }).waitFor();
  await little.waitFor();
  await page.evaluate(() => {
    window.profileFails = false;
  });
  await page.getByRole("button", { name: "刷新账号皮肤" }).click();
  await page.getByText("账号当前穿戴的皮肤", { exact: true }).waitFor();
  await page.getByRole("button", { name: "账号管理", exact: true }).click();
  assert.equal(
    await page
      .getByRole("region", { name: /离线账号/ })
      .getByRole("button", { name: /移除账号/ })
      .count(),
    0,
  );
  await page.getByRole("button", { name: "使用实例身份", exact: true }).click();
  await page
    .getByText("跟随实例 · 不是已保存的账号", { exact: true })
    .waitFor();
  await close();
  await clothes();
  await page.getByText("默认角色 · ari", { exact: true }).waitFor();
  const chooser = page.waitForEvent("filechooser");
  await page.getByRole("button", { name: "更换离线皮肤 · 选择 PNG" }).click();
  await (
    await chooser
  ).setFiles(
    fileURLToPath(new URL("../public/minecraft/alex.png", import.meta.url)),
  );
  await page.getByText("离线皮肤已保存。").waitFor();
  assert.equal(
    await page.evaluate(
      () =>
        window.skinCalls.at(-2)?.preview === "0" ||
        window.skinCalls.some(
          (c) =>
            c.cmd === "update_appearance" &&
            c.target.kind === "offline" &&
            c.preview === "0",
        ),
    ),
    true,
  );
  await page.getByRole("button", { name: "账号管理", exact: true }).click();
  async function create(name) {
    await page.getByRole("dialog").evaluate(d => Promise.all(d.getAnimations().map(a => a.finished)));
    const before = await page.getByRole("dialog").boundingBox();
    await page
      .getByRole("button", { name: "添加离线账号", exact: true })
      .click();
    const after = await page.getByRole("dialog").boundingBox();
    assert.ok(Math.abs(after.y - before.y) <= 1, "adding an account keeps the dialog header anchored");
    await page.getByLabel("离线玩家名").fill(name);
    await page.getByRole("button", { name: "添加并设为默认" }).click();
    await page.waitForFunction(
      (n) =>
        Array.from(document.querySelectorAll(".native-account-select")).some(
          (b) =>
            b.textContent.includes(n) &&
            b.getAttribute("aria-pressed") === "true",
        ),
      name,
    );
  }
  await create("Builder_One");
  await create("ExplorerTwo");
  await rows.filter({ hasText: "Builder_One" }).click();
  await close();
  await clothes();
  await page.getByRole("heading", { name: "Builder_One" }).waitFor();
  await page.getByRole("button", { name: "更换离线皮肤 · 选择 PNG" }).waitFor();
  assert.equal(
    await page.evaluate(() =>
      window.skinCalls.some(
        (c) => c.cmd === "get_account_skin" && c.id.startsWith("offline-"),
      ),
    ),
    false,
  );
  await page.getByRole("button", { name: "账号管理", exact: true }).click();
  if (sample)
    await page.screenshot({
      animations: "disabled",
      path: path.join(sample, "多离线身份.png"),
    });
  await page.getByRole("button", { name: "移除账号 Builder_One" }).click();
  await page.getByRole("button", { name: "确认移除" }).click();
  await rows.filter({ hasText: "Builder_One" }).waitFor({ state: "detached" });
  await page
    .getByText("跟随实例 · 不是已保存的账号", { exact: true })
    .waitFor();
  assert.equal(await rows.filter({ hasText: "ExplorerTwo" }).count(), 1);

  for (const mode of ["empty", "cached"]) {
    await page.evaluate(
      (mode) => sessionStorage.setItem("coldSkin", mode),
      mode,
    );
    await page.reload();
    await page.waitForFunction(
      () => typeof window.releaseProfile === "function",
    );
    await page
      .locator(".native-player-identity")
      .getByText("SameName", { exact: true })
      .waitFor();
    await page.locator(".native-player-area canvas").waitFor();
    if (mode === "empty") {
      await page
        .locator(".native-player-identity")
        .getByText("同步皮肤中", { exact: true })
        .waitFor();
      assert.ok(
        !(await sideFace.getAttribute("src")).includes("raster.localhost"),
      );
      await page.evaluate(() => window.releaseProfile());
      await page
        .locator(".native-player-identity")
        .getByText("微软正版", { exact: true })
        .waitFor();
    } else {
      await page.waitForFunction(() =>
        document
          .querySelector(".native-player-identity .skin-probe")
          ?.src.endsWith("c".repeat(40)),
      );
      if (sample)
        await page.screenshot({
          animations: "disabled",
          path: path.join(sample, "正版皮肤冷启动.png"),
        });
      await page.evaluate(() => {
        window.profileFails = true;
        window.releaseProfile();
      });
      await page
        .locator(".native-player-identity")
        .getByText(/显示上次皮肤/)
        .waitFor();
      assert.match(await sideFace.getAttribute("src"), /c{40}$/);
    }
  }
  console.log(
    "PASS: identity-specific faces and skin routes, isolated preview, add/switch/remove offline identities, and cold online appearance with delayed or failed refresh",
  );
} finally {
  await browser.close();
}
