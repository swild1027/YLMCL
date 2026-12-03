import {casePage,recordFailure} from "./caseTrace.mjs";
// Start pnpm dev first. Supply PLAYWRIGHT_MODULE / BROWSER_EXECUTABLE if needed.
import { createRequire } from "node:module";
import assert from "node:assert/strict";
const require = createRequire(import.meta.url);
const { chromium } = require(process.env.PLAYWRIGHT_MODULE || "playwright");
const browser = await chromium.launch({
  headless: true,
  executablePath: process.env.BROWSER_EXECUTABLE,
});
try {
  const page = await casePage(browser);
  const url = process.env.FRONTEND_URL || "http://127.0.0.1:1420";
  await page.goto(url + "/#download?category=game");
  const area = page.getByRole("region", { name: "目录交互样本" });
  await area.getByText("预览样本", { exact: false }).waitFor();
  assert.equal(
    await area.getByText("此游戏版本无发行", { exact: false }).count(),
    1,
  );
  assert.equal(await area.getByText("来源受限", { exact: false }).count(), 1);
  assert.equal(await area.getByText("组合冲突", { exact: false }).count(), 1);
  assert.equal(await area.getByText("兼容性未知", { exact: false }).count(), 1);
  assert.equal(
    await area
      .getByRole("button", { name: "确认样本（未接服务）" })
      .isDisabled(),
    true,
  );
  await area.getByRole("button", { name: "0.20.1" }).click();
  await area.getByText("当前样本选择：example-loader-a / 0.20.1").waitFor();
  await area.getByLabel("示例游戏版本").fill("other");
  await area.getByText("当前样本选择：未选择").waitFor();
  await area.getByText("该版本没有样本数据；这不代表真实目录为空。").waitFor();
  console.log(
    "PASS: labelled sample, availability/conflicts, version change clears choice",
  );
} catch (error) {
  await recordFailure(browser);
  throw error;
} finally {
  await browser.close();
}
