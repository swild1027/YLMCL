import assert from "node:assert/strict";
import fs from "node:fs/promises";
import path from "node:path";
import { chromium } from "playwright";

const browser = await chromium.launch({
  executablePath: process.env.BROWSER_EXECUTABLE,
});
try {
  const page = await browser.newPage({ viewport: { width: 900, height: 700 } });
  await page.goto(process.env.FRONTEND_URL);
  await page.locator(".app-shell").waitFor();
  await page.evaluate(() => {
    document.body.insertAdjacentHTML(
      "beforeend",
      `
      <dialog id="disclosure-fixture" class="dialog dialog-wide">
        <div class="dialog-body">
          <label class="field">来源<select id="control-short">
            <option>全部来源</option><option>Modrinth</option><option>CurseForge</option>
          </select></label>
          <details id="control-fold" class="version-panel version-advanced">
            <summary>组件与安装</summary><p>安装选项</p>
          </details>
        </div>
      </dialog>`,
    );
    document.querySelector("#disclosure-fixture").showModal();
  });
  const field = page.getByRole("combobox", { name: "来源" });
  const summary = page.locator("#control-fold > summary");
  const tilt = (locator, pseudo) =>
    locator.evaluate(
      (e, p) =>
        getComputedStyle(e, p).getPropertyValue("--disclosure-tilt").trim(),
      pseudo ?? null,
    );
  const settle = (locator) =>
    locator.evaluate((el) =>
      Promise.all(
        el
          .getAnimations({ subtree: true })
          .map((a) => a.finished.catch(() => {})),
      ),
    );
  assert.equal(await tilt(field), "37deg");
  assert.equal(await tilt(summary, "::after"), "37deg");
  assert.match(
    await field.evaluate((e) => getComputedStyle(e).backgroundImage),
    /linear-gradient/,
  );
  await settle(page.locator("#disclosure-fixture"));
  const bounds = await field.boundingBox();
  await field.click();
  assert.equal(await field.getAttribute("aria-expanded"), "true");
  const openAnimated = await field.evaluate((e) =>
    e.getAnimations().some((a) => a.transitionProperty === "--disclosure-tilt"),
  );
  assert.equal(openAnimated, true, "the short select's own arrow must animate");
  await settle(field);
  assert.equal(await tilt(field), "-37deg");
  assert.deepEqual(await field.boundingBox(), bounds);
  if (process.env.DISCLOSURE_EVIDENCE) {
    await fs.mkdir(process.env.DISCLOSURE_EVIDENCE, { recursive: true });
    await page.screenshot({
      path: path.join(process.env.DISCLOSURE_EVIDENCE, "控件展开.png"),
      animations: "disabled",
    });
  }
  await field.press("Escape");
  assert.equal(
    await field.evaluate((e) =>
      e
        .getAnimations()
        .some((a) => a.transitionProperty === "--disclosure-tilt"),
    ),
    true,
  );
  await settle(field);
  assert.equal(await tilt(field), "37deg");
  assert.equal(await field.evaluate((e) => e === document.activeElement), true);
  await summary.press("Enter");
  assert.equal(await summary.evaluate((e) => e.parentElement.open), true);
  await page.waitForFunction(
    () =>
      getComputedStyle(
        document.querySelector("#control-fold summary"),
        "::after",
      )
        .getPropertyValue("--disclosure-tilt")
        .trim() === "-37deg",
  );
  await summary.press("Enter");
  await page.waitForFunction(
    () =>
      getComputedStyle(
        document.querySelector("#control-fold summary"),
        "::after",
      )
        .getPropertyValue("--disclosure-tilt")
        .trim() === "37deg",
  );
  for (const reduced of ["system", "application"]) {
    await page.emulateMedia({
      reducedMotion: reduced === "system" ? "reduce" : "no-preference",
    });
    await page.evaluate(
      (flag) => (document.documentElement.dataset.reduceMotion = String(flag)),
      reduced === "application",
    );
    await field.click();
    assert.equal(await tilt(field), "-37deg");
    assert.equal(
      await field.evaluate((e) =>
        e
          .getAnimations()
          .some((a) => a.transitionProperty === "--disclosure-tilt"),
      ),
      false,
    );
    await field.press("Escape");
    assert.equal(await tilt(field), "37deg");
  }
  console.log(
    "PASS unified disclosure: short select, native summary, open/close animation, stable geometry, keyboard and reduced motion",
  );
} finally {
  await browser.close();
}
