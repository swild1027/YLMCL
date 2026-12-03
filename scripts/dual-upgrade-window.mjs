// Invoked only by the isolated signed-suite/desktop acceptance harness.
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { execFile } from "node:child_process";
import { promisify } from "node:util";
import fs from "node:fs/promises";
import path from "node:path";
import { createHash, randomBytes } from "node:crypto";
const require = createRequire(
  new URL("../frontend/package.json", import.meta.url),
);

export async function verifyDualUpgrade({ dir, port, invoke, inFrame }) {
  const { chromium } = require(process.env.PLAYWRIGHT_MODULE || "playwright");
  const browser = await chromium.connectOverCDP("http://127.0.0.1:" + port);
  try {
    const page = browser.contexts()[0].pages()[0],
      suite = page.frameLocator("iframe");
    const cdp = await page.context().newCDPSession(page);
    async function captureView(kind, target, scope) {
      for (const width of [1200, 390]) {
        await cdp.send("Emulation.setDeviceMetricsOverride", {
          width,
          height: 820,
          deviceScaleFactor: 1,
          mobile: false,
        });
        await target.scrollIntoViewIfNeeded();
        await target.evaluate(
          (el) =>
            new Promise((done) =>
              requestAnimationFrame(() => requestAnimationFrame(done)),
            ),
        );
        const layout = await scope.evaluate((el) => ({
          scroll: el.scrollWidth,
          width: el.clientWidth,
        }));
        assert.ok(
          layout.scroll <= layout.width + 1,
          kind + " overflows at " + width + ": " + JSON.stringify(layout),
        );
        await page.screenshot({
          path: path.join(dir, kind + "-" + width + ".png"),
          animations: "disabled",
        });
      }
      await cdp.send("Emulation.clearDeviceMetricsOverride");
    }
    await inFrame('show("plugins");void 0');
    await suite.getByText("环境对照与副本排查", { exact: true }).click();
    await suite.getByRole("button", { name: "核对当前文件" }).click();
    assert.equal(
      await suite.getByLabel("服主公开对照清单").count(),
      0,
      "a closed snapshot has no formatted text field",
    );
    await suite.getByText("可分享的身份和摘要", { exact: true }).click();
    const disk = JSON.parse(
      await suite
        .getByRole("textbox", { name: "服主公开对照清单" })
        .inputValue(),
    );
    assert.equal(disk.scope, "server_disk_not_client_requirements");
    await suite.getByRole("button", { name: "入服声明", exact: true }).click();
    await suite.getByRole("button", { name: "读取这台服的声明" }).click();
    await suite.getByLabel("Mod 标识", { exact: true }).fill("dual-probe");
    await suite.getByRole("button", { name: "加入必需项" }).click();
    await suite.getByRole("button", { name: "保存并生成分享文本" }).click();
    const declaration = JSON.parse(
      await suite
        .getByRole("textbox", { name: "可分享的服主声明" })
        .inputValue(),
    );
    assert.equal(declaration.source, "operator_declaration");
    assert.equal(declaration.requirements[0].mod_id, "dual-probe");
    assert.ok(!JSON.stringify(declaration).includes(dir));
    await captureView(
      "operator-declaration",
      suite.getByRole("button", { name: "保存并生成分享文本" }),
      suite.locator(".suite-environment"),
    );
    const id = await inFrame('document.querySelector("#server").value');
    const operator = (op, args = {}) =>
      invoke("suite_request", { request: { op, id, ...args } });
    const changeId = () => randomBytes(16).toString("hex");
    const expected = declaration.requirements;
    await operator("saveServerRequirements", {
      requestId: changeId(),
      requirements: [],
      expected,
    });
    await assert.rejects(
      () =>
        operator("saveServerRequirements", {
          requestId: changeId(),
          requirements: [],
          expected,
        }),
      /另一窗口|重新读取/,
    );
    // This selected disposable server has no actual Java. Verify the preflight stage, not a JVM launch.
    await fs.writeFile(
      path.join(dir, "初始服", "fixture.jar"),
      "never executed",
    );
    await assert.rejects(
      () =>
        operator("start", {
          requestId: changeId(),
          java: path.join(dir, "not-installed", "java.exe"),
          jar: "fixture.jar",
        }),
      /Java/,
    );
    const sample = await operator("diagnose");
    assert.deepEqual(
      [sample.attempt.stage, sample.attempt.failed, sample.attempt.pid],
      ["selecting_java", true, null],
    );
    const instance = await invoke("create_instance", {
      request: { name: "跨端验收副本", version: "1.20.1" },
    });
    const game = path.resolve(instance.game_dir),
      relative = path.relative(path.resolve(dir), game);
    assert.ok(
      relative && !relative.startsWith("..") && !path.isAbsolute(relative),
      "only write the freshly allocated fixture",
    );
    const version = path.join(game, "versions", "1.20.1");
    await fs.mkdir(version, { recursive: true });
    await fs.writeFile(
      path.join(version, "1.20.1.json"),
      JSON.stringify({
        id: "1.20.1",
        mainClass: "fixture.Main",
        assets: "legacy",
        type: "release",
      }),
    );
    await fs.writeFile(
      path.join(version, "1.20.1.jar"),
      "synthetic file, not executed",
    );
    const mods = path.join(game, "mods"),
      src = path.join(dir, "fabric-descriptor");
    await fs.mkdir(mods, { recursive: true });
    await fs.mkdir(src);
    await fs.writeFile(
      path.join(src, "fabric.mod.json"),
      JSON.stringify({
        schemaVersion: 1,
        id: "dual-probe",
        name: "Probe",
        version: "1",
        depends: { minecraft: "*" },
      }),
    );
    await promisify(execFile)(
      "pwsh",
      [
        "-NoProfile",
        "-Command",
        "$ErrorActionPreference='Stop';[IO.Compression.ZipFile]::CreateFromDirectory($env:YLMCL_INPUT,$env:YLMCL_JAR)",
      ],
      {
        windowsHide: true,
        env: {
          ...process.env,
          YLMCL_INPUT: src,
          YLMCL_JAR: path.join(mods, "probe.jar"),
        },
      },
    );
    const local = await invoke("play_checklist", { instanceId: instance.id });
    const tool = (request) => invoke("player_tool", { request });
    const check = await tool({
      op: "check_server_requirements",
      local: JSON.stringify(local),
      requirements: declaration.requirements,
    });
    assert.deepEqual(check.value.declarations_satisfied, ["dual-probe"]);
    const graph = await tool({
      op: "plan_mod_trials",
      instance_id: instance.id,
      candidates: [],
    });
    assert.deepEqual(graph.value.plan.groups[0].active, ["probe.jar"]);
    const recipe = await tool({
      op: "environment_recipe",
      instance_id: instance.id,
    });
    assert.equal(recipe.value.manual.length, 1);
    const output = path.join(dir, "public-portion.mrpack");
    await tool({
      op: "export_environment_recipe",
      instance_id: instance.id,
      token: recipe.value.token,
      target: output,
    });
    assert.ok((await fs.stat(output)).size > 0);
    const image = path.join(dir, "fixture.png");
    await fs.copyFile(
      new URL("../frontend/src/assets/temurin-official.png", import.meta.url),
      image,
    );
    await tool({
      op: "pin_moment",
      instance_id: instance.id,
      id: "binary-check",
      note: "截图校验",
      screenshot: image,
    });
    const actual = await page.evaluate(async (id) => {
      const bytes = await window.__TAURI_INTERNALS__.invoke("moment_image", {
        instanceId: id,
        id: "binary-check",
      });
      if (!(bytes instanceof ArrayBuffer))
        throw Error("expected a binary response");
      return Array.from(
        new Uint8Array(await crypto.subtle.digest("SHA-256", bytes)),
        (b) => b.toString(16).padStart(2, "0"),
      ).join("");
    }, instance.id);
    assert.equal(
      actual,
      createHash("sha256")
        .update(await fs.readFile(image))
        .digest("hex"),
    );
    await page.locator(".workspace-nav button").first().click();
    await page.locator(".sidebar").waitFor();
    await page.evaluate((id) => {
      location.hash =
        "instances?version=" + encodeURIComponent(id) + "&tab=overview";
    }, instance.id);
    await page.getByRole("button", { name: /开黑前对个单/ }).click();
    const dialog = page.getByRole("dialog", { name: "开黑前对个单" });
    await dialog.getByRole("button", { name: "选择朋友的清单" }).waitFor();
    assert.equal(
      await dialog.locator("pre").count(),
      0,
      "closed evidence is not materialized",
    );
    await captureView(
      "player-checklist",
      dialog.getByRole("button", { name: "选择朋友的清单" }),
      dialog,
    );
    await dialog.getByText("核对入服要求", { exact: true }).click();
    await dialog
      .getByRole("textbox", { name: "服主发来的入服要求" })
      .fill(JSON.stringify(declaration));
    await dialog.getByRole("button", { name: "核对这份游戏" }).click();
    await dialog.getByText("满足 1 项，不代表已实际连服。").waitFor();
    await dialog.getByText("分享下载清单", { exact: true }).click();
    await dialog.getByRole("button", { name: "查找可分享的下载来源" }).click();
    await dialog.getByText(/可下载 0 项；需手动取得 1 项/).waitFor();
    await dialog.getByRole("button", { name: "关闭对话框" }).click();
    await page.locator(".server-tab").click();
    await suite.locator("h1").waitFor();
    await inFrame('show("preferences");void 0');
    const order = suite.locator("button[data-order-key]");
    await order.nth(1).waitFor();
    const moved = await order.nth(1).getAttribute("data-order-key");
    await order.nth(1).focus();
    await page.keyboard.press("Enter");
    assert.equal(await order.first().getAttribute("data-order-key"), moved);
    assert.equal(await order.first().getAttribute("aria-disabled"), "true");
    assert.ok(await order.first().evaluate(node => document.activeElement === node));
    console.log("PASS keyboard reordering keeps focus on the moved item, including at the top");
    console.log(
      "PASS signed operator declaration → real player check; group plan, private-source omission, mrpack export and identical binary screenshot",
    );
  } finally {
    await browser.close();
  }
}
