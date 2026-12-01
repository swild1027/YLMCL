import { createRequire } from "node:module";
import assert from "node:assert/strict";
import fs from "node:fs/promises";
import path from "node:path";

// Uses only the fresh WindowProbe instance created by game-window-reclaim.
export async function verifyRepairJourney({
  port,
  dir,
  instance,
  task,
  invoke,
  until,
  global = false,
}) {
  const { chromium } = createRequire(import.meta.url)(
    process.env.PLAYWRIGHT_MODULE || "playwright",
  );
  const connection = await chromium.connectOverCDP("http://127.0.0.1:" + port);
  try {
    const page = connection.contexts()[0].pages()[0];
    page.setDefaultTimeout(20000);
    const other = await invoke("create_instance", {
      request: { name: "另一份首页游戏", version: "1.20.1" },
    });
    await invoke("select_instance", { request: { instance_id: other.id } });
    const original = (
      await invoke("get_version_settings", {
        request: { instance_id: instance.id },
      })
    ).settings;
    if (global) {
      const expected = await invoke("get_launch_defaults");
      await invoke("save_launch_defaults", {
        expected,
        defaults: { ...expected, pre_launch_command: "exit /b 9" },
      });
    } else
      await invoke("set_version_settings", {
        request: {
          instance_id: instance.id,
          settings: { ...original, pre_launch_command: "exit /b 9" },
        },
      });
    const detail = await invoke("status_download", { id: task });
    assert.equal(detail.instance_id, instance.id);
    assert.equal(detail.state, "succeeded");
    await page.reload();
    await page.evaluate((k) => {
      location.hash = "download?category=tasks&task=" + encodeURIComponent(k);
    }, task);
    const launch = page.getByRole("button", {
      name: "启动游戏「" + instance.name + "」",
      exact: true,
    });
    await launch.click();
    const modal = page.getByRole("dialog", { name: "启动 · " + instance.name });
    await modal.getByRole("button", { name: "查看运行与诊断" }).click();
    await page
      .locator(".runtime-record .runtime-conclusion[data-error=true]")
      .waitFor();
    const failureHash = new URL(page.url()).hash;
    const failed = new URLSearchParams(failureHash.split("?")[1]);
    assert.equal(failed.get("instance"), instance.id);
    assert.ok(failed.get("attempt"));
    const retryButton = page.locator(".native-diagnostics [data-action=launch]");
    assert.ok(!(await retryButton.getAttribute("class")).includes("button-primary"));
    assert.ok((await page.getByRole("button", { name: global ? "检查全局启动前命令" : "检查实例启动前命令" }).getAttribute("class")).includes("button-primary"));
    await page.screenshot({ path: path.join(dir, "failure.png") });
    await page
      .getByRole("button", {
        name: global ? "检查全局启动前命令" : "检查实例启动前命令",
      })
      .click();
    const editor = global
      ? page.locator(".launch-defaults")
      : page.getByRole("region", { name: "版本设置" });

    const command = editor.getByLabel(
      global ? "全局启动前命令" : "启动前执行命令",
      { exact: true },
    );
    assert.equal(await command.inputValue(), "exit /b 9");
    await command.fill("");
    await editor.getByRole("button", { name: "保存并返回诊断" }).click();
    await page
      .locator(".runtime-record .runtime-conclusion[data-error=true]")
      .waitFor();
    assert.equal(new URL(page.url()).hash, failureHash);
    if (global)
      assert.equal(
        (await invoke("get_launch_defaults")).pre_launch_command,
        null,
      );
    assert.equal(
      (
        await invoke("get_version_settings", {
          request: { instance_id: instance.id },
        })
      ).settings.pre_launch_command,
      undefined,
    );
    await page.getByText(/设置已保存。重试会生成新记录/).waitFor();
    assert.ok((await retryButton.getAttribute("class")).includes("button-primary"));
    await retryButton.click();
    await page.waitForFunction((old) => location.hash !== old, failureHash);
    const retry = new URLSearchParams(new URL(page.url()).hash.split("?")[1]);
    assert.equal(retry.get("instance"), instance.id);
    assert.notEqual(retry.get("attempt"), failed.get("attempt"));
    const session = await until(async () => {
      const attempts = await invoke("launch_attempts", {
        instanceId: instance.id,
      });
      const id = attempts.find(
        (a) => a.id === retry.get("attempt"),
      )?.session_id;
      if (!id) return null;
      return (
        await invoke("list_instance_sessions", { instanceId: instance.id })
      ).sessions.find((s) => s.session_id === id && s.exit_code === 0);
    }, "retry produced its own normally exited JVM session");
    assert.equal(session.instance_id, instance.id);
    const attempts = await invoke("launch_attempts", {
      instanceId: instance.id,
    });
    const first = attempts.find((a) => a.id === failed.get("attempt")),
      next = attempts.find((a) => a.id === retry.get("attempt"));
    assert.ok(first?.error && !first.session_id);
    assert.ok(next?.session_id);
    assert.equal(
      (await invoke("launcher_state")).selected_instance_id,
      other.id,
    );
    await fs.writeFile(
      path.join(dir, "repair-journey.json"),
      JSON.stringify(
        {
          instance: instance.id,
          home: other.id,
          failed: first.id,
          retried: next.id,
          session: next.session_id,
        },
        null,
        2,
      ),
    );
    await page.screenshot({ path: path.join(dir, "recovered.png") });
  } finally {
    await connection.close();
  }
}
