
import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";
import { checkPanelWorkspace } from "../server-panel-window.mjs";

const [exe, suiteZip, scratch] = process.argv.slice(2);
if (!exe || !suiteZip || !scratch) throw Error("Usage: node scripts/gpui/run-remote-panel.mjs <native exe> <signed suite zip> <scratch>");
await checkPanelWorkspace({
  async verifyNative({base, key}) {
    const script = fileURLToPath(new URL("./verify-remote-panel.ps1", import.meta.url));
    const child = spawn("pwsh", [
      "-NoProfile", "-File", script, "-Exe", exe, "-SuiteZip", suiteZip,
      "-Scratch", scratch, "-Base", base,
    ], { windowsHide: true, stdio: "inherit", env: { ...process.env, YLMCL_PANEL_FIXTURE_KEY: key } });
    await new Promise((resolve, reject) => {
      child.once("error", reject);
      child.once("exit", (code, signal) => code === 0 ? resolve() :
        reject(Error("Native panel check failed: " + (signal || code))));
    });
  },
});
console.log("Loopback verified exact MCSManager writes, one archive, one Pterodactyl backup and one on-demand log read");
