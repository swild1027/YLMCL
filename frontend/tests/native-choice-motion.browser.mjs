import assert from "node:assert/strict";
import { chromium } from "playwright";

const browser = await chromium.launch({
  executablePath: process.env.BROWSER_EXECUTABLE,
});
try {
  const page = await browser.newPage({ viewport: { width: 860, height: 620 } });
  await page.goto(process.env.FRONTEND_URL);
  await page.waitForFunction(
    () => document.querySelector("#root")?.firstElementChild,
  );
  await page.evaluate(() => {
    document.head.append(
      Object.assign(document.createElement("style"), {
        // Verify functionality even when the engine's themed native picker isn't used.
        textContent: "select { appearance:none !important; }",
      }),
    );
    document.body.insertAdjacentHTML(
      "beforeend",
      `
      <dialog id="choice-test">
        <form>
          <label for="platform-fixture">测试核心</label>
          <select name="platform" id="platform-fixture">
            <optgroup label="服务端">
              <option value="paper">Paper</option>
              <option value="spigot" disabled>Spigot</option>
              <option value="bukkit">Bukkit</option>
            </optgroup>
          </select>
          <button type="button" id="outside-choice">关闭菜单</button>
        </form>
      </dialog>`,
    );
    const dialog = document.querySelector("#choice-test");
    dialog.showModal();
    window.__choiceChanges = [];
    dialog.addEventListener("change", (e) =>
      window.__choiceChanges.push(new FormData(e.target.form).get("platform")),
    );
  });
  const field = page.getByRole("combobox", { name: "测试核心", exact: true });
  const panel = page.locator(".choice-menu");
  const open = page.locator(".choice-menu:popover-open");
  await field.click();
  await open.getByRole("option", { name: "Paper", exact: true }).waitFor();
  assert.equal(await field.evaluate((el) => el.matches(":open")), false);
  assert.equal(await field.getAttribute("aria-expanded"), "true");
  const spaces = await page.evaluate(() => {
    const select = document
      .querySelector("#platform-fixture")
      .getBoundingClientRect();
    const panel = document.querySelector(".choice-menu");
    const box = panel.getBoundingClientRect();
    return {
      gap: box.top - select.bottom,
      transition: getComputedStyle(panel).transitionProperty,
      layout: select.toJSON(),
      width: document.documentElement.scrollWidth,
    };
  });
  assert.ok(spaces.gap >= 0 && spaces.gap <= 10);
  assert.match(spaces.transition, /\boverlay\b/);
  await panel.evaluate((el) =>
    Promise.all(el.getAnimations().map((a) => a.finished)),
  );
  const exit = await field.evaluate(async (el) => {
    el.dispatchEvent(
      new KeyboardEvent("keydown", {
        key: "Escape",
        bubbles: true,
        cancelable: true,
      }),
    );
    const panel = document.querySelector(".choice-menu");
    // Flush styles while the outgoing layer is still paintable.
    const css = getComputedStyle(panel);
    const canHit = css.pointerEvents;
    const running = panel
      .getAnimations()
      .some(
        (a) =>
          a.transitionProperty === "opacity" ||
          a.transitionProperty === "display",
      );
    return {
      canHit,
      running,
      focus: document.activeElement === el,
      modal: document.querySelector("#choice-test").open,
    };
  });
  assert.deepEqual(exit, {
    canHit: "none",
    running: true,
    focus: true,
    modal: true,
  });
  await field.press("Space");
  await field.press("ArrowDown");
  await field.press("Enter");
  assert.equal(await field.inputValue(), "bukkit");
  await field.click();
  await open.getByRole("option", { name: "Paper", exact: true }).click();
  assert.deepEqual(await page.evaluate(() => window.__choiceChanges), [
    "bukkit",
    "paper",
  ]);
  await field.click();
  await field.press("Tab");
  assert.equal(await open.count(), 0);
  assert.equal(
    await page.evaluate(() => document.activeElement?.id),
    "outside-choice",
  );
  for (const reduce of ["system", "application"]) {
    await page.emulateMedia({
      reducedMotion: reduce === "system" ? "reduce" : "no-preference",
    });
    await page.evaluate((reduce) => {
      document.documentElement.dataset.reduceMotion = String(
        reduce === "application",
      );
    }, reduce);
    await field.click();
    assert.equal(
      await panel.evaluate((el) => getComputedStyle(el).transitionDuration),
      "0s",
    );
    await field.press("Escape");
    assert.equal(await open.count(), 0);
  }
  const legacy = await browser.newPage();
  await legacy.addInitScript(() => {
    Object.defineProperty(HTMLElement.prototype, "showPopover", { value: undefined, configurable: true });
  });
  await legacy.goto(process.env.FRONTEND_URL);
  await legacy.waitForFunction(()=>document.querySelector("#root")?.firstElementChild);
  await legacy.evaluate(() => {
    document.body.insertAdjacentHTML("beforeend", '<dialog id="legacy-fixture"><select aria-label="旧运行时来源"><option>Modrinth</option><option>CurseForge</option></select></dialog>');
    document.querySelector("#legacy-fixture").showModal();
  });
  const legacySource = legacy.getByRole("combobox",{name:"旧运行时来源"});
  await legacySource.click();
  const fallback = legacy.locator(".choice-menu:not([popover])");
  await fallback.getByRole("option",{name:"CurseForge",exact:true}).click();
  assert.equal(await legacySource.inputValue(),"CurseForge");
  await legacy.close();
  console.log(
    "PASS chooser: viewport anchor, themed list, lightweight exit with inert hit test, keyboard, native form, reduced motion",
  );
} finally {
  await browser.close();
}
