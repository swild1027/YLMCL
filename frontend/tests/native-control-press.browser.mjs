import assert from "node:assert/strict";
import { chromium } from "playwright";

const browser = await chromium.launch({
  executablePath: process.env.BROWSER_EXECUTABLE,
});
try {
  const page = await browser.newPage({ viewport: { width: 900, height: 700 } });
  await page.goto(process.env.FRONTEND_URL);
  await page.waitForFunction(
    () => document.querySelector("#root")?.firstElementChild,
  );
  await page.evaluate(() => {
    document.body.insertAdjacentHTML(
      "beforeend",
      `
      <dialog id="press-fixture">
        <button class="button button-primary" id="press-action">执行操作</button>
        <button type="button" role="tab" aria-selected="false" id="press-tab">列表页签</button>
        <label><input type="checkbox" id="press-check">可选项</label>
        <div class="config-field"><input type="checkbox" role="switch" id="press-switch" aria-label="运行开关"></div>
        <input type="range" aria-label="拖动条">
        <button disabled id="press-disabled">不可用</button>
      </dialog>`,
    );
    document.querySelector("#press-fixture").showModal();
    window.actionCount = 0;
    document.querySelector("#press-action").onclick = () =>
      window.actionCount++;
    document.querySelector("#press-tab").onclick = (e) =>
      e.currentTarget.setAttribute("aria-selected", "true");
  });
  const action = page.getByRole("button", { name: "执行操作", exact: true });
  await action.hover();
  const bounds = await action.boundingBox();
  await page.mouse.down();
  assert.equal(await action.getAttribute("data-control-down"), "");
  await action.evaluate((el) =>
    Promise.all(el.getAnimations().map((a) => a.finished)),
  );
  const pressed = await action.evaluate((el) => getComputedStyle(el).boxShadow);
  assert.match(pressed, /inset/);
  assert.deepEqual(
    await action.boundingBox(),
    bounds,
    "visual press must not shrink its hit target",
  );
  assert.equal(await page.evaluate(() => window.actionCount), 0);
  await page.mouse.up();
  assert.equal(await page.evaluate(() => window.actionCount), 1);
  await action.evaluate((el) =>
    Promise.all(el.getAnimations().map((a) => a.finished)),
  );
  assert.equal(await action.getAttribute("data-control-down"), null);
  assert.notEqual(
    await action.evaluate((el) => getComputedStyle(el).boxShadow),
    pressed,
  );
  await action.evaluate((el) => {
    el.dispatchEvent(
      new PointerEvent("pointerdown", {
        pointerId: 11,
        button: 0,
        isPrimary: true,
        bubbles: true,
      }),
    );
    el.dispatchEvent(
      new PointerEvent("pointerup", {
        pointerId: 11,
        button: 0,
        isPrimary: true,
        bubbles: true,
      }),
    );
    el.click();
    if (!el.hasAttribute("data-control-down") || window.actionCount !== 2)
      throw Error("quick feedback must not delay the original click");
  });
  await page.waitForFunction(
    () => !document.querySelector("[data-control-down]"),
  );
  await action.focus();
  await page.keyboard.down("Space");
  assert.equal(await action.getAttribute("data-control-down"), "");
  await page.keyboard.up("Space");
  assert.equal(await page.evaluate(() => window.actionCount), 3);
  await page.waitForFunction(
    () => !document.querySelector("[data-control-down]"),
  );
  await action.evaluate((el) => {
    el.dispatchEvent(
      new PointerEvent("pointerdown", {
        pointerId: 12,
        button: 0,
        isPrimary: true,
        bubbles: true,
      }),
    );
    el.dispatchEvent(
      new PointerEvent("pointercancel", {
        pointerId: 12,
        isPrimary: true,
        bubbles: true,
      }),
    );
    if (el.hasAttribute("data-control-down"))
      throw Error("cancel left press state behind");
  });
  await page.getByText("可选项", { exact: true }).click();
  const checkbox = page.getByRole("checkbox", { name: "可选项" });
  assert.equal(await checkbox.isChecked(), true);
  assert.match(
    await checkbox.evaluate(
      (el) => getComputedStyle(el, "::before").transitionProperty,
    ),
    /transform/,
  );
  const toggle = page.getByRole("switch", { name: "运行开关" });
  await toggle.click();
  assert.equal(await toggle.isChecked(), true);
  assert.match(
    await toggle.evaluate(
      (el) => getComputedStyle(el, "::before").transitionProperty,
    ),
    /transform/,
  );
  await page.getByRole("tab", { name: "列表页签" }).click();
  assert.match(
    await page
      .getByRole("tab")
      .evaluate((el) => getComputedStyle(el).transitionProperty),
    /background-color/,
  );
  const slider = page.getByRole("slider");
  await slider.hover();
  await page.mouse.down();
  assert.equal(await page.locator("[data-control-down]").count(), 0);
  await page.mouse.up();
  await page.emulateMedia({ reducedMotion: "reduce" });
  await action.click();
  assert.equal(await action.getAttribute("data-control-down"), null);
  assert.equal(
    await checkbox.evaluate(
      (el) => getComputedStyle(el, "::before").transitionDuration,
    ),
    "0s",
  );
  assert.equal(await page.evaluate(() => window.actionCount), 4);
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await page.evaluate(() => { document.documentElement.dataset.reduceMotion = "true"; });
  await action.click();
  assert.equal(await action.getAttribute("data-control-down"), null);
  assert.equal(await action.evaluate(el => getComputedStyle(el).transitionDuration), "0s");
  await page.locator("#press-disabled").evaluate(el => el.dispatchEvent(new PointerEvent("pointerdown", {
    button:0, pointerId:19, isPrimary:true, bubbles:true,
  })));
  assert.equal(await page.locator("#press-disabled").getAttribute("data-control-down"), null);
  assert.equal(await page.evaluate(() => window.actionCount), 5);
  console.log(
    "PASS control feedback: bounds, immediate action, rapid press, keyboard, cancellation, check mark, sliding thumb, tab, reduced motion",
  );
} finally {
  await browser.close();
}
