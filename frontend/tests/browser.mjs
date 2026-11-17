import { readdir } from "node:fs/promises";
import { createRequire } from "node:module";
import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

const root = fileURLToPath(new URL("../", import.meta.url));
const require = createRequire(import.meta.url);
try {
  require.resolve(process.env.PLAYWRIGHT_MODULE || "playwright");
} catch {
  throw new Error("Set PLAYWRIGHT_MODULE to an installed Playwright module.");
}
const scripts = (await readdir(new URL("./", import.meta.url)))
  .filter((file) => file.endsWith(".browser.mjs"))
  .sort();
let failures = 0;
for (const mode of ["development", "native"]) {
  const vite = await createServer({
    root,
    mode,
    server: { host: "127.0.0.1", port: 0, strictPort: true, watch: null },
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
