// CI traces are opt-in and use only the synthetic browser fixtures.
import { mkdir } from "node:fs/promises";
import path from "node:path";
import { randomUUID } from "node:crypto";
const active = new WeakSet();
export async function casePage(browser, options) {
  const page = await browser.newPage(options);
  if (process.env.YLMCL_BROWSER_TRACES) {
    await page
      .context()
      .tracing.start({ screenshots: true, snapshots: true, sources: false });
    active.add(page.context());
  }
  return page;
}
export async function recordFailure(browser) {
  const dir = process.env.YLMCL_BROWSER_TRACES;
  if (!dir) return;
  for (const ctx of browser.contexts()) {
    if (!active.delete(ctx)) continue;
    try {
      await mkdir(dir, { recursive: true });
      await ctx.tracing.stop({
        path: path.join(
          dir,
          path.basename(process.argv[1]) + "-" + randomUUID() + ".zip",
        ),
      });
    } catch (error) {
      console.warn("Could not save failure trace:", error.message);
    }
  }
}
