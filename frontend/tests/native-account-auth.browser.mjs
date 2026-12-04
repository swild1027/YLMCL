import assert from "node:assert/strict";
import { createRequire } from "node:module";
import path from "node:path";
import { casePage, recordFailure } from "./caseTrace.mjs";

const { chromium } = createRequire(import.meta.url)(
  process.env.PLAYWRIGHT_MODULE || "playwright",
);
const browser = await chromium.launch({
  executablePath: process.env.BROWSER_EXECUTABLE,
});

try {
  const page = await casePage(browser, {
    viewport: { width: 900, height: 620 },
  });
  page.setDefaultTimeout(8000);
  await page.addInitScript(() => {
    const probe = (window.authHandoffProbe = {
      calls: [],
      states: {},
      holdStart: false,
      holdCopy: false,
      failCopy: false,
      failOpen: false,
    });
    let attemptId = 0;
    const summary = (id) => ({
      attempt_id: id,
      state: probe.states[id],
      user_code: "TEST-CODE",
      verification_uri: "https://www.microsoft.com/link",
      expires_in_seconds: 900,
      interval_seconds: 1,
    });
    window.__TAURI_INTERNALS__ = {
      transformCallback: () => 1,
      convertFileSrc: (p) => p,
      async invoke(command, args) {
        switch (command) {
          case "list_accounts":
            return { accounts: [] };
          case "list_instances":
            return { instances: [], issues: [] };
          case "launcher_state":
            return { settings: {}, isolation_policy: "off" };
          case "get_appearance":
            return {
              target: args.target,
              display_name: "Player",
              model: "classic",
              source: "default",
            };
          case "suite_info":
            return { installed: false };
          case "start_auth": {
            const id = "fixture-" + ++attemptId;
            probe.states[id] = "waiting_for_user";
            probe.calls.push([command, id]);
            if (probe.holdStart)
              await new Promise((resolve) => {
                probe.releaseStart = resolve;
              });
            return summary(id);
          }
          case "auth_status":
            probe.calls.push([command, args.request.attempt_id]);
            return summary(args.request.attempt_id);
          case "cancel_auth":
            probe.calls.push([command, args.request.attempt_id]);
            probe.states[args.request.attempt_id] = "cancelled";
            return summary(args.request.attempt_id);
          case "copy_auth_code":
            probe.calls.push([command, args]);
            if (probe.holdCopy)
              await new Promise((resolve) => {
                probe.releaseCopy = resolve;
              });
            if (probe.failCopy) throw Error("fixture clipboard failure");
            return;
          case "open_auth_verification":
            probe.calls.push([command, args]);
            if (probe.failOpen) throw Error("fixture opener failure");
            return;
          default:
            return null;
        }
      },
    };
  });

  await page.goto(process.env.FRONTEND_URL || "http://127.0.0.1:1420");
  const dialog = page.getByRole("dialog", { name: "账号管理" });
  const button = (name) => dialog.getByRole("button", { name, exact: true });
  const log = () =>
    page.evaluate(() =>
      window.authHandoffProbe.calls.filter(
        ([command]) =>
          command === "copy_auth_code" || command === "open_auth_verification",
      ),
    );
  const waitForCall = (command, id) =>
    page.waitForFunction(
      ([cmd, attempt]) =>
        window.authHandoffProbe.calls.some(
          ([name, target]) =>
            name === cmd &&
            (typeof target === "string"
              ? target === attempt
              : target.attemptId === attempt),
        ),
      [command, id],
    );
  const openAccounts = () =>
    page.getByRole("button", { name: "账号与启动身份", exact: true }).click();
  const start = () => button("添加微软账号").click();
  const back = () => button("返回账号列表").click();
  const set = (settings) =>
    page.evaluate(
      (patch) => Object.assign(window.authHandoffProbe, patch),
      settings,
    );
  const evidence = process.env.YLMCL_AUTH_EVIDENCE;
  const capture = async (name) => {
    if (evidence)
      await dialog.screenshot({
        animations: "disabled",
        path: path.join(evidence, name),
      });
  };

  await openAccounts();
  await set({ holdCopy: true });
  await start();
  await waitForCall("copy_auth_code", "fixture-1");
  await dialog.getByText("TEST-CODE", { exact: true }).waitFor();
  assert.deepEqual(await log(), [
    ["copy_auth_code", { attemptId: "fixture-1" }],
  ]);
  assert.equal(await button("取消本次授权").isEnabled(), true);
  await page.evaluate(() => window.authHandoffProbe.releaseCopy());
  await dialog
    .getByText("授权代码已复制，已打开默认浏览器。请在微软网页上粘贴代码。")
    .waitFor();
  await waitForCall("auth_status", "fixture-1");
  assert.deepEqual(await log(), [
    ["copy_auth_code", { attemptId: "fixture-1" }],
    ["open_auth_verification", { attemptId: "fixture-1" }],
  ]);
  await capture("自动复制并打开.png");
  await back();

  await set({ holdCopy: false, failCopy: true });
  await start();
  await dialog
    .getByRole("alert")
    .filter({ hasText: "已打开微软授权页，但未能自动复制" })
    .waitFor();
  await capture("剪贴板不可用.png");
  await set({ failCopy: false });
  await button("复制微软授权代码").click();
  await dialog.getByText("授权代码已复制。", { exact: true }).waitFor();
  await back();

  await set({ failOpen: true });
  await start();
  await dialog
    .getByRole("alert")
    .filter({ hasText: "未能自动打开浏览器" })
    .waitFor();
  await set({ failOpen: false });
  await button("打开微软授权页").click();
  await dialog.getByText("已在系统浏览器打开微软授权页。").waitFor();
  await back();

  // Cancel while copy IPC is still pending; it may finish, but must not open a browser.
  await set({ holdCopy: true });
  await start();
  await waitForCall("copy_auth_code", "fixture-4");
  await button("取消本次授权").click();
  await dialog.getByRole("heading", { name: "授权已取消" }).waitFor();
  await page.evaluate(() => window.authHandoffProbe.releaseCopy());

  await set({ holdStart: true, holdCopy: false });
  await button("重新授权").click();
  await waitForCall("start_auth", "fixture-5");
  await back();
  await button("添加微软账号").waitFor();
  assert.equal(await button("添加微软账号").isEnabled(), true);
  await page.evaluate(() => window.authHandoffProbe.releaseStart());
  await waitForCall("cancel_auth", "fixture-5");

  // Resolve a late attempt in the same tick as starting the title-bar close animation.
  await set({ releaseStart: null });
  await start();
  await page.waitForFunction(
    () => typeof window.authHandoffProbe.releaseStart === "function",
  );
  await button("关闭对话框").evaluate((element) => {
    element.click();
    window.authHandoffProbe.releaseStart();
  });
  await waitForCall("cancel_auth", "fixture-6");
  await dialog.waitFor({ state: "hidden" });
  assert.deepEqual(
    (await log()).filter(([, args]) =>
      ["fixture-4", "fixture-5", "fixture-6"].includes(args.attemptId),
    ),
    [["copy_auth_code", { attemptId: "fixture-4" }]],
  );
  console.log(
    "PASS Microsoft device-code handoff: copy before browser, manual recovery, no open after cancellation or dismissal",
  );
} catch (error) {
  await recordFailure(browser);
  throw error;
} finally {
  await browser.close();
}
