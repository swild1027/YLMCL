import assert from "node:assert/strict";
import { execFile, spawn } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs/promises";
import net from "node:net";
import path from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { promisify } from "node:util";

const [exe, jdk, scratch] = process.argv.slice(2);
if (![exe, jdk, scratch].every((v) => v && path.isAbsolute(v)))
  throw Error("Expected absolute launcher, JDK and scratch paths");
const exec = promisify(execFile);
const dir = await fs.mkdtemp(path.join(scratch, "game-window-"));
const source = path.join(dir, "pack");
const base = path.join(source, "Client/.minecraft/versions/base");
await fs.mkdir(base, { recursive: true });
const probe = path.join(dir, "WindowProbe.java");
await fs.writeFile(
  probe,
  "public class WindowProbe { public static void main(String[] a) throws Exception { Thread.sleep(16000); } }",
);
await exec(path.join(jdk, "bin/javac.exe"), ["--release", "17", probe], {
  windowsHide: true,
});
const jar = path.join(base, "base.jar");
await exec(
  path.join(jdk, "bin/jar.exe"),
  ["cf", jar, "-C", dir, "WindowProbe.class"],
  { windowsHide: true },
);
const bytes = await fs.readFile(jar);
await fs.writeFile(
  path.join(base, "base.json"),
  JSON.stringify({
    id: "base",
    clientVersion: "1.20.1",
    mainClass: "WindowProbe",
    minecraftArguments: "--username ${auth_player_name}",
    javaVersion: { majorVersion: 17 },
    downloads: {
      client: {
        url: "http://127.0.0.1:1/local.jar",
        size: bytes.length,
        sha1: createHash("sha1").update(bytes).digest("hex"),
      },
    },
  }),
);
const profile = path.join(source, "Client/.minecraft/versions/probe");
await fs.mkdir(profile);
await fs.writeFile(
  path.join(profile, "probe.json"),
  JSON.stringify({
    id: "probe",
    inheritsFrom: "base",
    mainClass: "WindowProbe",
  }),
);
const zip = path.join(dir, "game.zip");
await exec(
  "pwsh",
  [
    "-NoProfile",
    "-Command",
    "[IO.Compression.ZipFile]::CreateFromDirectory($env:FIXTURE_SOURCE,$env:FIXTURE_ZIP)",
  ],
  {
    env: { ...process.env, FIXTURE_SOURCE: source, FIXTURE_ZIP: zip },
    windowsHide: true,
  },
);
const server = net.createServer();
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const port = server.address().port;
await new Promise((r) => server.close(r));
const child = spawn(
  exe,
  [
    "--data-dir=" + path.join(dir, "data"),
    "--webview-data-dir=" + path.join(dir, "webview"),
  ],
  {
    env: {
      ...process.env,
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: "--remote-debugging-port=" + port,
    },
    windowsHide: true,
    stdio: "ignore",
  },
);
async function until(read, label) {
  for (let i = 0; i < 250; i++) {
    if (child.exitCode !== null) throw Error("Launcher exited during " + label);
    const value = await read().catch(() => null);
    if (value) return value;
    await sleep(150);
  }
  throw Error("Timeout waiting for " + label);
}
const targets = async () =>
  (
    await (await fetch("http://127.0.0.1:" + port + "/json/list")).json()
  ).filter((t) => t.type === "page" && t.url.includes("tauri.localhost"));
async function sample() {
  const script = `$all = Get-CimInstance Win32_Process
    $nodes=@([int]$env:FIXTURE_HOST); $seen=@()
    while ($nodes.Count) {
      $seen += $nodes
      $nodes=@($all | Where-Object { $nodes -contains [int]$_.ParentProcessId -and $seen -notcontains [int]$_.ProcessId } | ForEach-Object { [int]$_.ProcessId })
    }
    $root=Get-Process -Id $env:FIXTURE_HOST -ErrorAction Stop
    [pscustomobject]@{hostBytes=$root.WorkingSet64; privateBytes=$root.PrivateMemorySize64; webviews=@($all | Where-Object {$seen -contains [int]$_.ProcessId -and $_.Name -eq 'msedgewebview2.exe'}).Count; managers=@($all | Where-Object {$seen -contains [int]$_.ProcessId -and $_.Name -eq 'ylmcl-server-suite.exe'}).Count} | ConvertTo-Json -Compress`;
  return JSON.parse(
    (
      await exec("pwsh", ["-NoProfile", "-Command", script], {
        env: { ...process.env, FIXTURE_HOST: String(child.pid) },
        windowsHide: true,
      })
    ).stdout,
  );
}
let ws;
try {
  const original = await until(
    async () => (await targets())[0],
    "original WebView",
  );
  ws = new WebSocket(original.webSocketDebuggerUrl);
  await new Promise((resolve, reject) => {
    ws.onopen = resolve;
    ws.onerror = reject;
  });
  let sequence = 0;
  const evaluate = (expression) =>
    new Promise((resolve, reject) => {
      const id = ++sequence;
      const receive = ({ data }) => {
        const msg = JSON.parse(data);
        if (msg.id !== id) return;
        clearTimeout(timeout);
        ws.removeEventListener("message", receive);
        if (msg.error || msg.result.exceptionDetails)
          reject(
            Error(JSON.stringify(msg.error || msg.result.exceptionDetails)),
          );
        else resolve(msg.result.result.value);
      };
      const timeout = setTimeout(() => {
        ws.removeEventListener("message", receive);
        reject(Error("Runtime.evaluate timeout"));
      }, 30000);
      ws.addEventListener("message", receive);
      ws.send(
        JSON.stringify({
          id,
          method: "Runtime.evaluate",
          params: { expression, returnByValue: true, awaitPromise: true },
        }),
      );
    });
  const invoke = (cmd, args = {}) =>
    evaluate(
      `window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)},${JSON.stringify(args)})`,
    );
  await until(
    () =>
      evaluate(
        'location.hostname === "tauri.localhost" && typeof window.__TAURI_INTERNALS__?.invoke === "function"',
      ),
    "launcher IPC initialization",
  );
  const java = path.join(jdk, "bin/java.exe");
  const job = await invoke("start_download", {
    recipe: {
      kind: "import_pack",
      request: {
        pack: { path: zip, name: "窗口回收测试", java },
        installer_java: null,
      },
    },
  });
  assert.equal(
    (await invoke("wait_download", { id: job.task_id })).state,
    "succeeded",
  );
  const instance = (await invoke("list_instances")).instances.find(
    (i) => i.name === "窗口回收测试",
  );
  assert.ok(instance?.installed);
  const before = await sample();
  let closed;
  ws.onclose = () => {
    closed = performance.now();
  };
  const started = performance.now();
  await evaluate(
    `window.__TAURI_INTERNALS__.invoke("launch_instance",{instanceId:${JSON.stringify(instance.id)}});void 0`,
  );
  await until(async () => closed, "destroyed WebView");
  await sleep(1500);
  const during = await sample();
  assert.equal(during.managers, 0);
  const restored = await until(
    async () => (await targets()).find((t) => t.id !== original.id),
    "restored window",
  );
  const report = {
    hostPid: child.pid,
    before,
    during,
    closedMs: Math.round(closed - started),
    restoredMs: Math.round(performance.now() - started),
    oldPage: original.id,
    newPage: restored.id,
  };
  await fs.writeFile(
    path.join(dir, "game-window.json"),
    JSON.stringify(report, null, 2),
  );
  console.log(dir, report);
} finally {
  ws?.close();
  child.kill();
}
