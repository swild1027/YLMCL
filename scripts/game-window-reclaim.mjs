import assert from "node:assert/strict";
import { execFile, spawn } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs/promises";
import net from "node:net";
import path from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { promisify } from "node:util";

const [exe, jdk, scratch, mode = "close"] = process.argv.slice(2);
if (![exe, jdk, scratch].every((v) => v && path.isAbsolute(v)))
  throw Error("Expected absolute launcher, JDK and scratch paths");
assert.ok(["close", "keep", "early-exit", "slow"].includes(mode));
const exec = promisify(execFile);
const dir = await fs.mkdtemp(path.join(scratch, "game-window-"));
const source = path.join(dir, "pack");
const base = path.join(source, "Client/.minecraft/versions/base");
await fs.mkdir(base, { recursive: true });
const probe = path.join(dir, "WindowProbe.java");
await fs.writeFile(
  probe,
  `public class WindowProbe {
    public static void main(String[] a) throws Exception {
      System.out.println("WINDOW_PROBE_LOADING");
      Thread.sleep(${mode === "slow" ? 23500 : 6000});
      ${mode === "early-exit" ? 'System.err.println("WINDOW_PROBE_FAILED"); System.exit(7);' : `
      javax.swing.SwingUtilities.invokeAndWait(() -> {
        var window = new javax.swing.JFrame("Minecraft - delayed window fixture");
        window.setSize(400, 260);
        window.setLocationRelativeTo(null);
        window.setVisible(true);
      });
      System.out.println("WINDOW_PROBE_VISIBLE " + System.currentTimeMillis());
      Thread.sleep(5000);
      System.exit(0);
      `}
    }
  }`,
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
  const send = (method, params) =>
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
        else resolve(msg.result);
      };
      const timeout = setTimeout(() => {
        ws.removeEventListener("message", receive);
        reject(Error(`${method} timeout`));
      }, 30000);
      ws.addEventListener("message", receive);
      ws.send(
        JSON.stringify({
          id,
          method,
          params,
        }),
      );
    });
  const evaluate = (expression) => send("Runtime.evaluate", {
    expression, returnByValue: true, awaitPromise: true,
  }).then((reply) => reply.result.value);
  async function screenshot(name) {
    const { data } = await send("Page.captureScreenshot", { format: "png" });
    await fs.writeFile(path.join(dir, name), Buffer.from(data, "base64"));
  }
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
  if (mode === "keep") {
    await evaluate('location.hash = "settings?section=launch"; void 0');
    await until(() => evaluate('document.querySelector(".native-settings select option[value=keep_open]") !== null'), "launch window setting");
    await evaluate(`{
      const select = document.querySelector(".native-settings option[value=keep_open]").parentElement;
      select.value = "keep_open";
      select.dispatchEvent(new Event("change", { bubbles: true }));
      void 0;
    }`);
    assert.equal(await evaluate('localStorage.getItem("ylmcl:launch-window")'), "keep_open");
  }
  const route = "#tools?instance=" + encodeURIComponent(instance.id);
  await evaluate(`location.hash = ${JSON.stringify(route)}; void 0`);
  await until(() => evaluate('Boolean(document.querySelector(\'[data-action="launch"]:not(:disabled)\'))'), "launch action");
  const before = await sample();
  let closed;
  let closedAt;
  ws.onclose = () => {
    closed = performance.now();
    closedAt = Date.now();
  };
  const started = performance.now();
  await evaluate('document.querySelector(\'[data-action="launch"]\').click(); void 0');
  await until(() => {
    assert.ok(!closed, "launcher closed before a game window");
    return evaluate('document.querySelector(".runtime-launch-progress")?.textContent.includes("正在等待游戏窗口")');
  }, "waiting-for-window progress");
  await until(() => evaluate('document.querySelector(".runtime-launch-progress pre")?.textContent.includes("WINDOW_PROBE_LOADING")'), "visible startup log");
  assert.equal((await targets())[0]?.id, original.id);
  const game = await until(async () => (await invoke("list_instance_sessions", { instanceId: instance.id })).sessions[0], "game session");
  let during;
  let restored = original;
  if (mode === "slow") {
    await until(() => evaluate('document.querySelector(".runtime-launch-progress")?.textContent.includes("游戏窗口尚未出现")'), "slow-window progress");
    assert.equal((await targets())[0]?.id, original.id);
    await screenshot("waiting-for-window.png");
  }
  if (mode === "close" || mode === "slow") {
    await until(async () => closed, "destroyed WebView after game window");
    const output = await fs.readFile(game.log_path, "utf8");
    const visibleAt = Number(output.match(/WINDOW_PROBE_VISIBLE (\d+)/)?.[1]);
    assert.ok(visibleAt && closedAt >= visibleAt, "launcher closed before the JVM showed its window");
    assert.ok(closedAt - visibleAt < 2500, "launcher stayed open after the window was detected");
    await sleep(1000);
    during = await sample();
    assert.equal(during.managers, 0);
    restored = await until(async () => (await targets()).find((t) => t.id !== original.id), "restored window");
    restored = await until(async () => (await targets()).find((t) => t.id === restored.id && new URL(t.url).hash === route), "restored diagnostics route");
  } else {
    const text = mode === "keep" ? "已检测到游戏窗口" : "游戏进程在窗口出现前已退出";
    await until(() => evaluate(`document.querySelector(".runtime-launch-progress")?.textContent.includes(${JSON.stringify(text)})`), text);
    assert.ok(!closed);
    assert.equal((await targets())[0]?.id, original.id);
    if (mode === "early-exit") {
      const terminal = (await invoke("list_instance_sessions", { instanceId: instance.id })).sessions[0];
      assert.equal(terminal.exit_code, 7);
      await until(() => evaluate('document.querySelector(".runtime-launch-progress pre")?.textContent.includes("WINDOW_PROBE_FAILED")'), "early exit log");
      await until(() => evaluate('document.querySelector(".runtime-sessions")?.textContent.includes("退出码 7") && !document.querySelector(\'[data-action="launch"]\')?.disabled'), "consistent exit and launch controls");
      await screenshot("early-exit.png");
    } else {
      await until(async () => (await invoke("list_instance_sessions", { instanceId: instance.id })).sessions[0]?.exit_code === 0, "normal game exit");
      assert.equal((await targets())[0]?.id, original.id);
    }
    during = await sample();
  }
  const report = {
    mode,
    hostPid: child.pid,
    before,
    during,
    closedMs: closed ? Math.round(closed - started) : null,
    restoredMs: Math.round(performance.now() - started),
    oldPage: original.id,
    newPage: restored.id,
    restoredRoute: new URL(restored.url).hash,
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
