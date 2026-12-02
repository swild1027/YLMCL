import { readdir } from "node:fs/promises";
import { createRequire } from "node:module";
import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../", import.meta.url));
const require = createRequire(import.meta.url);
// A missing shared prerequisite is one setup failure, not a failure of every case.
async function prepareBrowserSuite() {
  let createServer, chromium;
  try {
    ({ createServer } = await import("vite"));
    ({ chromium } = require(process.env.PLAYWRIGHT_MODULE || "playwright"));
  } catch (cause) {
    throw new Error("Cannot load browser test dependencies. In frontend/ run pnpm install --frozen-lockfile." +
      (process.env.PLAYWRIGHT_MODULE ? " Check the configured PLAYWRIGHT_MODULE." : ""), { cause });
  }
  try {
    const browser = await chromium.launch({ headless: true, executablePath: process.env.BROWSER_EXECUTABLE });
    await browser.close();
  } catch (cause) {
    const hint = process.env.BROWSER_EXECUTABLE ? "Check the configured BROWSER_EXECUTABLE."
      : "In frontend/ run pnpm exec playwright install chromium --only-shell.";
    throw new Error("Cannot start the browser for this suite. " + hint, { cause });
  }
  return createServer;
}
const createServer = await prepareBrowserSuite();
const scripts = (await readdir(new URL("./", import.meta.url)))
  .filter((file) => file.endsWith(".browser.mjs"))
  .sort();
let failures = 0;
for (const mode of ["development", "native"]) {
  const vite = await createServer({
    root,
    mode,
    server: { host: "127.0.0.1", port: 0, strictPort: true },
    clearScreen: false,
  });
  try {
    await vite.listen();
    const { port } = vite.httpServer.address();
    for (const script of scripts.filter((file) => file.startsWith("native-") === (mode === "native"))) {
      console.log("Running", script);
      const code = await new Promise((resolve, reject) => {
        const child = spawn(process.execPath, ["tests/" + script], {
          cwd: root,
          env: { ...process.env, FRONTEND_URL: "http://127.0.0.1:" + port },
          stdio: "inherit",
          windowsHide: true,
        });
        child.on("error", reject);
        child.on("exit", (code) => resolve(code ?? 1));
      });
      if (code !== 0) failures += 1;
    }
  } finally {
    await vite.close();
  }
}
if (failures > 0) {
  console.error(failures + " browser script(s) failed");
  process.exitCode = 1;
}
