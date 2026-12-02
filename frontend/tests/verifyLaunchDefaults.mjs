import assert from "node:assert/strict";

export async function verifyLaunchDefaults(page) {
  await page.setViewportSize({ width: 1280, height: 820 });
  const url = new URL(page.url());
  url.search = "?launch-defaults";
  url.hash = "settings?section=defaults";
  await page.goto(url.href);
  const form = page.locator(".launch-defaults");
  const save = form.getByRole("button", { name: "保存默认值" });
  const field = form.getByLabel("默认内存（MiB）", { exact: true });
  const slider = form.getByRole("slider", { name: "调节默认内存（MiB）" });
  assert.equal(await field.getAttribute("max"), "16384");
  const automatic = form.getByRole("button", { name: "自动估算" });
  const fixed = form.getByRole("button", { name: "固定额度" });
  const hint = page.locator(".action-hint-popup:popover-open");
  assert.equal(await save.getAttribute("data-action-hint"), null);
  await automatic.hover();
  assert.equal(await hint.count(), 0, "passing the pointer must not flash help");
  await form.locator("h2").first().hover();
  await page.waitForTimeout(620);
  assert.equal(await hint.count(), 0);
  await fixed.hover();
  await hint.waitFor();
  assert.match(await hint.innerText(), /6144 MiB.*不会一启动就占满/);
  assert.equal(await fixed.getAttribute("aria-description"), await hint.innerText());
  await hint.hover();
  await page.waitForTimeout(220);
  assert.ok(await hint.isVisible(), "the pointer may move onto the explanation");
  if (process.env.DEFAULTS_SHOTS) await page.screenshot({path: process.env.DEFAULTS_SHOTS + "/memory-hint.png"});
  await page.keyboard.press("Escape");
  await hint.waitFor({state:"detached"});
  await fixed.focus();
  await page.keyboard.press("Shift+Tab");
  assert.equal(await automatic.evaluate(n => n === document.activeElement), true);
  assert.match(await hint.innerText(), /Mod 数量/);
  await page.keyboard.press("Escape");
  assert.equal(await fixed.getAttribute("aria-pressed"), "true", "reading never changes strategy");
  await slider.press("End");
  assert.equal(await field.inputValue(), "16384");
  await field.fill("65536");
  assert.ok(await save.isDisabled());
  await form
    .getByRole("alert")
    .filter({ hasText: "超过本机可设上限" })
    .waitFor();
  await field.fill("6144");
  assert.ok(await save.isEnabled()); // Current free memory is not the hard limit.
  await form.locator("summary").filter({ hasText: "游戏窗口" }).click();
  await form.getByLabel("游戏窗口模式").selectOption("sized");
  await form.getByLabel("宽度（像素）").fill("1440");
  await form.locator("summary").filter({ hasText: "游戏 Java" }).click();
  const javaPolicy = form.getByLabel("Java 选择方式");
  await javaPolicy.hover();
  assert.match(await hint.innerText(), /按 Minecraft 的版本来选/);
  await javaPolicy.selectOption("range");
  await form.getByLabel("最低主版本").fill("17");
  await save.click();
  await form.getByRole("status").filter({ hasText: "已保存" }).waitFor();
  const route = (hash) =>
    page.evaluate((hash) => {
      location.hash = hash;
    }, hash);
  await route("instances?version=fabric&tab=settings");
  const editor = page.getByRole("region", { name: "版本设置" });
  const summary = editor.locator(".instance-policy-editors > details > summary");
  await summary.getByText("6 GiB", { exact: true }).waitFor();
  await summary.getByText("1440 × 720").waitFor();
  const localFixed = editor.getByRole("radio", { name: "自定义" });
  await editor.locator(".version-memory-choice label").filter({hasText:"自定义"}).hover();
  assert.match(await hint.innerText(), /6144 MiB/);
  await localFixed.check();
  const localField = editor.getByLabel("自定义内存（MiB）", { exact: true });
  assert.equal(await localField.getAttribute("max"), "16384");
  await localField.fill("65536");
  assert.ok(
    await editor.getByRole("button", { name: "保存设置" }).isDisabled(),
  );
  await localField.fill("8192");
  await editor.getByRole("button", { name: "保存设置" }).click();
  await editor.getByText("已保存。", { exact: true }).waitFor();
  await route("instances?version=vanilla&tab=settings");
  await summary.getByText("6 GiB", { exact: true }).waitFor();
  await route("instances?version=fabric&tab=settings");
  await summary.getByText("8 GiB", { exact: true }).waitFor();
  await editor.getByRole("radio", { name: "跟随全局" }).check();
  await editor.getByRole("button", { name: "保存设置" }).click();
  await summary.getByText("6 GiB", { exact: true }).waitFor();
  await editor.getByRole("button", { name: "查看全局默认值" }).click();
  assert.equal(await form.getByLabel("宽度（像素）").inputValue(), "1440");
  const dir = process.env.DEFAULTS_SHOTS;
  if (dir) {
    await form
      .getByText("游戏默认值", { exact: true })
      .scrollIntoViewIfNeeded();
    await page.screenshot({ path: dir + "/defaults-desktop.png" });
    await page.setViewportSize({ width: 900, height: 620 });
    await form.getByRole("button", { name: "自动估算" }).click();
    await page.screenshot({ path: dir + "/defaults-compact.png" });
    await form.getByRole("button", { name: "撤销修改" }).click();
    await page.setViewportSize({ width: 1280, height: 820 });
  }
  await form.getByLabel("默认内存（MiB）", { exact: true }).fill("5120");
  await save.click();
  await form.getByRole("status").filter({ hasText: "已保存" }).waitFor();
  await route("instances?version=fabric&tab=settings");
  await summary.getByText("5 GiB", { exact: true }).waitFor();
  if (dir) await page.screenshot({ path: dir + "/instance-defaults.png" });
  url.search = "?memory-read-error";
  url.hash = "settings?section=defaults";
  await page.goto(url.href);
  const retry = form.getByRole("button",{name:"重新读取"});
  await retry.waitFor();
  assert.equal(await form.getByRole("slider").count(),0);
  await page.evaluate(()=>{window.memoryReadRecovered=true});
  await retry.click();
  assert.equal(await field.getAttribute("max"),"16384");
  console.log(
    "Startup defaults: explicit override, second instance, restore inheritance and edited global value passed.",
  );
}
