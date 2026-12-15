// Keep receipts, do not keep a launcher's writable profile in its receipts.
// Only the directory that this call created is eligible for cleanup.
import { lstat, mkdtemp, realpath, rm, rmdir, writeFile } from "node:fs/promises";
import { isAbsolute, dirname, join, resolve } from "node:path";

const marker = ".ylmcl-test-root";
const inputs = ["pack", "data", "webview", "WindowProbe.java", "WindowProbe.class",
  "game.zip", "original-moved.zip", "fabric.mod.json", "removed-probe-hud.jar", "second-hud.jar"];

export async function withTestWindow(parent, run) {
  if (!isAbsolute(parent)) throw Error("Expected absolute fixture parent");
  const base = await realpath(parent);
  const dir = await mkdtemp(join(base, "game-window-"));
  const owned = await lstat(dir, { bigint: true });
  await writeFile(join(dir, marker), "", { flag: "wx" });
  try {
    return await run(dir);
  } finally {
    const current = await lstat(dir, { bigint: true });
    if (!current.isDirectory() || current.isSymbolicLink()
        || current.dev !== owned.dev || current.ino !== owned.ino
        || dirname(dir) !== base || resolve(await realpath(dir)) !== resolve(dir)) {
      throw Error("Test folder changed. No cleanup attempted.");
    }
    for (const name of inputs) {
      const target = resolve(dir, name);
      if (dirname(target) !== dir) throw Error("Unexpected fixture path");
      const info = await lstat(target).catch((error) => {
        if (error.code !== "ENOENT") throw error;
      });
      if (!info) continue;
      if (info.isSymbolicLink() || resolve(await realpath(target)) !== target) {
        throw Error("Unexpected link in test workspace. Kept the isolation marker.");
      }
      await rm(target, { force: true, recursive: info.isDirectory(), maxRetries: 8, retryDelay: 125 });
    }
    await rm(join(dir, marker));
    // A failed setup may have produced no useful evidence at all.
    await rmdir(dir).catch((error) => {
      if (error.code !== "ENOTEMPTY" && error.code !== "EEXIST") throw error;
    });
  }
}
