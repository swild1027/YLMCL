import { spawn, execFile } from "node:child_process";
import { promisify } from "node:util";
import fs from "node:fs/promises";
import path from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import assert from "node:assert/strict";
import net from "node:net";
const [exe, pkg, scratch] = process.argv.slice(2);
if (![exe, pkg, scratch].every((v) => v && path.isAbsolute(v)))
  throw Error(
    "Usage: node scripts/server-suite-window-smoke.mjs <desktop.exe> <signed suite.zip> <scratch parent>",
  );
const dir = await fs.mkdtemp(path.join(scratch, "window-")),
  data = path.join(dir, "data"),
  s = net.createServer();
await new Promise((r) => s.listen(0, "127.0.0.1", r));
const port = s.address().port;
await new Promise((r) => s.close(r));
console.log(dir);
const child = spawn(
  exe,
  [
    "--data-dir=" + data,
    "--webview-data-dir=" + path.join(dir, "profile"),
    "--server-console",
  ],
  {
    windowsHide: true,
    env: {
      ...process.env,
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: "--remote-debugging-port=" + port,
    },
    stdio: "ignore",
  },
);
let ws,
  n = 0;
const pending = new Map(),
  ctx = [],
  errors = [];
async function poll(fn, t) {
  let last;
  for (let i = 0; i < 150; i++) {
    try {
      const v = await fn();
      if (v) return v;
    } catch (e) {
      last = e;
    }
    await sleep(120);
  }
  throw Error(t + " " + (last || ""));
}
async function send(method, params = {}, sessionId) {
  const id = ++n;
  const p = new Promise((r, j) => pending.set(id, { r, j }));
  ws.send(JSON.stringify({ id, method, params, sessionId }));
  return p;
}
async function run(expression, contextId, sessionId) {
  const v = await send(
    "Runtime.evaluate",
    { expression, contextId, awaitPromise: true, returnByValue: true },
    sessionId,
  );
  if (v.exceptionDetails) throw Error(JSON.stringify(v.exceptionDetails));
  return v.result.value;
}
const invoke = (cmd, args) =>
  run(
    "window.__TAURI_INTERNALS__.invoke(" +
      JSON.stringify(cmd) +
      "," +
      JSON.stringify(args || {}) +
      ")",
  );
try {
  const page = await poll(
    async () =>
      (
        await (await fetch("http://127.0.0.1:" + port + "/json/list")).json()
      ).find((t) => t.type === "page" && t.url.includes("tauri.localhost")),
    "WebView startup",
  );
  ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((r) => (ws.onopen = r));
  ws.onmessage = ({ data }) => {
    const m = JSON.parse(data);
    if (m.id) {
      const p = pending.get(m.id);
      pending.delete(m.id);
      if (m.error) p.j(Error(m.error.message));
      else p.r(m.result);
    } else if (m.method === "Runtime.executionContextCreated")
      ctx.push({ ...m.params.context, sessionId: m.sessionId });
    else if (m.method === "Target.attachedToTarget")
      send("Runtime.enable", {}, m.params.sessionId).catch(() => {});
    else if (
      m.method === "Log.entryAdded" ||
      m.method === "Runtime.exceptionThrown"
    )
      errors.push(m.params);
  };
  await send("Runtime.enable");
  await send("Log.enable");
  await send("Target.setAutoAttach", {
    autoAttach: true,
    flatten: true,
    waitForDebuggerOnStart: false,
  });
  const host = () => run("document.body.innerText");
  await poll(
    async () => (await host()).includes("选择官方套件"),
    "direct launch " + (await host()),
  );
  assert.equal((await invoke("suite_info")).installed, false);
  const bad = path.join(dir, "damaged.zip");
  const bytes = await fs.readFile(pkg);
  await fs.writeFile(bad, bytes.subarray(0, Math.floor(bytes.length / 2)));
  await assert.rejects(invoke("suite_install_local", { path: bad }));
  assert.equal((await invoke("suite_info")).installed, false);
  const wrongSignature = path.join(dir, "wrong-signature.zip");
  await fs.copyFile(pkg, wrongSignature);
  const damage =
    "$ErrorActionPreference='Stop'; $z=[IO.Compression.ZipFile]::Open($env:YLMCL_TEST_BAD_ZIP,'Update'); try { $sig=$z.GetEntry('release.sig').Open(); try { $b=$sig.ReadByte(); $sig.Position=0; $sig.WriteByte($b -bxor 1) } finally { $sig.Dispose() } } finally { $z.Dispose() }";
  await promisify(execFile)("pwsh", ["-NoProfile", "-Command", damage], {
    windowsHide: true,
    env: { ...process.env, YLMCL_TEST_BAD_ZIP: wrongSignature },
  });
  await assert.rejects(
    invoke("suite_install_local", { path: wrongSignature }),
    /签名/,
  );
  await invoke("suite_install_local", { path: pkg });
  await run("location.reload();void 0");
  await poll(() => run('!!document.querySelector("iframe")'), "iframe mount");
  async function inFrame(fn) {
    for (const c of ctx.slice().reverse()) {
      if (!c.auxData?.isDefault) continue;
      try {
        if (
          await run('!!document.querySelector("#content")', c.id, c.sessionId)
        )
          return await run(fn, c.id, c.sessionId);
      } catch {}
    }
  }
  await poll(
    () => inFrame('document.querySelector("h1")?.innerText==="我的服务器"'),
    "signed iframe, contexts " + JSON.stringify(ctx),
  );
  const root = path.join(dir, "测试工作台");
  await fs.mkdir(root);
  await fs.writeFile(path.join(root, "server.properties"), "motd=test\n");
  await fs.writeFile(path.join(root, "start.bat"), "rem test fixture");
  await inFrame(
    'document.querySelector("input").value=' +
      JSON.stringify(root) +
      ';[...document.querySelectorAll("button")].find(b=>b.innerText==="识别目录").click();void 0',
  );
  await poll(
    () =>
      inFrame(
        '[...document.querySelectorAll("button")].some(b=>b.innerText==="接入这个目录")',
      ),
    "inspect",
  );
  await inFrame(
    '[...document.querySelectorAll("button")].find(b=>b.innerText==="接入这个目录").click();void 0',
  );
  await poll(
    () => inFrame('document.body.innerText.includes("保存启动设置")'),
    "registered overview",
  );
  await inFrame(
    '[...document.querySelectorAll("button")].find(b=>b.innerText==="工作台设置").click();void 0',
  );
  await poll(
    () => inFrame('document.body.innerText.includes("关联本机客户端")'),
    "paired client management",
  );
  await inFrame(
    '[...document.querySelectorAll("button")].find(b=>b.innerText==="运行概览").click();void 0',
  );
  await poll(
    () => inFrame('document.body.innerText.includes("保存启动设置")'),
    "overview",
  );
  await fs.writeFile(
    path.join(dir, "overview.png"),
    Buffer.from((await send("Page.captureScreenshot")).data, "base64"),
  );
  assert.equal(
    await inFrame('document.querySelector(".block").naturalWidth>0'),
    true,
  );
  await send("Emulation.setDeviceMetricsOverride", {
    width: 900,
    height: 620,
    deviceScaleFactor: 1,
    mobile: false,
  });
  assert.equal(
    await inFrame("document.documentElement.scrollWidth<=innerWidth"),
    true,
  );
  await fs.writeFile(
    path.join(dir, "compact.png"),
    Buffer.from((await send("Page.captureScreenshot")).data, "base64"),
  );
  await run(
    '[...document.querySelectorAll("button")].find(b=>b.innerText==="玩家启动器").click();void 0',
  );
  await poll(
    () =>
      run(
        '!!document.querySelector(".app-shell") && !document.querySelector("iframe")',
      ),
    "player return",
  );
  await run(
    '[...document.querySelectorAll("button")].find(b=>b.innerText==="服主控制台").click();void 0',
  );
  await poll(
    () => inFrame('document.body.innerText.includes("测试工作台")'),
    "reopen",
  );
  console.log(
    "PASS direct launch, signed install, opaque iframe handshake, directory inspection, registration, inventory, image, switch back and reopen",
  );
} finally {
  console.log("diagnostics", JSON.stringify(errors).slice(-2500));
  if (ws) {
    const t = await send("Target.getTargets").catch(() => null);
    await fs.writeFile(
      path.join(dir, "diagnostics.json"),
      JSON.stringify({ errors, ctx, t }),
    );
    ws.close();
  }
  child.kill();
}
