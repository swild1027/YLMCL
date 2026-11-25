import { spawn, execFile } from "node:child_process";
import { promisify } from "node:util";
import fs from "node:fs/promises";
import path from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import assert from "node:assert/strict";
import net from "node:net";
import { checkCatalogNavigation } from "./server-catalog-navigation.mjs";
const [exe, pkg, scratch] = process.argv.slice(2);
const liveCatalog = process.argv.includes("--live-catalog");
const legacyPackage = process.argv
  .find((arg) => arg.startsWith("--legacy-package="))
  ?.slice("--legacy-package=".length);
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
async function poll(fn, t, attempts = 150) {
  let last;
  for (let i = 0; i < attempts; i++) {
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
  if (ws.readyState !== WebSocket.OPEN) throw Error("WebView disconnected");
  const p = new Promise((r, j) => pending.set(id, { r, j }));
  const timer = setTimeout(
    () => pending.get(id)?.j(Error(method + " timed out")),
    5000,
  );
  try {
    ws.send(JSON.stringify({ id, method, params, sessionId }));
    return await p;
  } finally {
    clearTimeout(timer);
    pending.delete(id);
  }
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
  ws.onclose = () => {
    for (const op of pending.values()) op.j(Error("WebView disconnected"));
  };
  ws.onmessage = ({ data }) => {
    const m = JSON.parse(data);
    if (m.id) {
      const p = pending.get(m.id);
      if (!p) return;
      if (m.error) p.j(Error(m.error.message));
      else p.r(m.result);
    } else if (m.method === "Runtime.executionContextCreated")
      ctx.push({ ...m.params.context, sessionId: m.sessionId });
    else if (m.method === "Target.detachedFromTarget") {
      for (let i = ctx.length - 1; i >= 0; i--)
        if (ctx[i].sessionId === m.params.sessionId) ctx.splice(i, 1);
    } else if (m.method === "Target.attachedToTarget")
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
  const host = () => run('document.body?.innerText ?? ""');
  await poll(
    async () => (await host()).includes("选择官方套件"),
    "direct launch",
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
  const modeNav = 'nav[aria-label="工作区模式"]';
  assert.equal(
    await run(
      `document.querySelector('${modeNav} [aria-current="page"]').textContent`,
    ),
    "服主端模式",
  );
  for (const [width, height] of [
    [1280, 820],
    [900, 620],
    [390, 740],
  ]) {
    await send("Emulation.setDeviceMetricsOverride", {
      width,
      height,
      deviceScaleFactor: 1,
      mobile: false,
    });
    const layout = await inFrame(`(() => {
      const [create, load] = [...document.querySelectorAll(".library-card")].map(b => b.getBoundingClientRect());
      return { columns: create.top === load.top ? 2 : 1, importClosed: document.querySelector(".import-directory").hidden,
        fits: document.querySelector("main").scrollWidth <= document.querySelector("main").clientWidth };
    })()`);
    assert.deepEqual(layout, {
      columns: width > 620 ? 2 : 1,
      importClosed: true,
      fits: true,
    });
    assert.equal(
      await run(
        "document.querySelector('.titlebar').scrollWidth <= document.querySelector('.titlebar').clientWidth",
      ),
      true,
    );
    await fs.writeFile(
      path.join(dir, "library-" + width + ".png"),
      Buffer.from((await send("Page.captureScreenshot")).data, "base64"),
    );
  }
  await send("Emulation.clearDeviceMetricsOverride");
  await checkCatalogNavigation({ run, inFrame, poll });
  if (liveCatalog) {
    const click = async (label) => {
      await poll(
        () =>
          inFrame(`(() => {
        const button = [...document.querySelectorAll("button")].find(b => !b.disabled && b.textContent.includes(${JSON.stringify(label)}));
        if (!button) return false;
        button.click();
        return true;
      })()`),
        label,
      );
    };
    await click("新建服务端");
    await poll(
      () =>
        inFrame(
          'Boolean(document.querySelector("#content label select")?.value)',
        ),
      "official version selector",
    );
    assert.equal(
      await inFrame(
        'document.querySelectorAll("#content input:not([type=checkbox])").length',
      ),
      0,
    );
    await click("Paper");
    await poll(
      () =>
        inFrame(
          'document.body.innerText.includes("选择 Paper 版本") && Boolean(document.querySelector("#content label select")?.value)',
        ),
      "Paper version selector",
      450,
    );
    await click("社区整合包");
    await poll(
      () => inFrame('Boolean(document.querySelector(".catalog-row"))'),
      "Modrinth home",
    );
    await inFrame(
      'document.querySelector("#content input").value="SmoothServer";void 0',
    );
    await click("搜索");
    await poll(
      () =>
        inFrame(
          '/Smooth\\s*Server/i.test(document.querySelector(".catalog-row strong")?.textContent ?? "")',
        ),
      "Modrinth search",
    );
    await click("选择版本");
    await poll(
      () =>
        inFrame(
          'Boolean(document.querySelector(".pack-detail select")?.value)',
        ),
      "pack game list",
    );
    await inFrame(
      'const gameSelect = document.querySelector(".pack-detail select"); gameSelect.value="1.21.1";gameSelect.dispatchEvent(new Event("change"));void 0',
    );
    await poll(
      () =>
        inFrame(
          'document.querySelector(".pack-detail")?.textContent.includes("Fabric-SmoothS v1.2")',
        ),
      "real Modrinth releases",
    );
    await click("选用此发行版");
    assert.equal(
      await inFrame(
        '[...document.querySelectorAll("button")].find(b=>b.textContent==="下载并创建").disabled',
      ),
      true,
    );
    await fs.writeFile(
      path.join(dir, "server-pack-selection.png"),
      Buffer.from((await send("Page.captureScreenshot")).data, "base64"),
    );
    await send("Emulation.setDeviceMetricsOverride", {
      width: 900,
      height: 620,
      deviceScaleFactor: 1,
      mobile: false,
    });
    assert.equal(
      await inFrame(
        'document.querySelector("main").scrollWidth <= document.querySelector("main").clientWidth',
      ),
      true,
    );
    await send("Emulation.clearDeviceMetricsOverride");
    await inFrame(
      'document.querySelector(".pack-search input").value="All the Mods 10"; const sourceChoice = document.querySelector(".pack-search select"); sourceChoice.value="curseforge-v1";sourceChoice.dispatchEvent(new Event("change"));void 0',
    );
    await poll(
      () =>
        inFrame(
          'document.querySelector(".catalog-results")?.getAttribute("aria-busy") === "false"',
        ),
      "CurseForge source response",
      450,
    );
    const curseforgeNotice = await inFrame(
      'document.querySelector("[role=status]").textContent',
    );
    if (curseforgeNotice.includes("CurseForge")) {
      console.log("CurseForge source response:", curseforgeNotice);
    } else {
      const project = (
        await invoke("suite_pack_search", {
          request: {
            source: "curseforge-v1",
            category: "modpack",
            search: "All the Mods 10",
            page: { offset: 0, limit: 18 },
          },
        })
      ).items.find((row) => /^All the Mods 10\s*-/i.test(row.title));
      assert.ok(project, "The actual ATM10 project is present");
      const files = await invoke("suite_pack_files", {
        request: {
          source: "curseforge-v1",
          project_id: project.project_id,
          game_version: "1.21.1",
          page: { offset: 0, limit: 18 },
        },
      });
      assert.ok(
        files.files.length,
        "CurseForge linked server releases are present",
      );
      await fs.writeFile(
        path.join(dir, "curseforge-releases.json"),
        JSON.stringify({ project, files }, null, 2),
      );
      console.log("CurseForge live ATM10 server releases:", files.files.length);
    }
    await click("返回我的服务器");
    console.log(
      "PASS original and Paper version selection, real Modrinth search and release list, CurseForge source switch and EULA gate",
    );
  }
  const cardPoint = await inFrame(`(() => {
    const r = document.querySelector(".library-card[aria-controls]").getBoundingClientRect();
    return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
  })()`);
  const frameOrigin = await run(`(() => {
    const r = document.querySelector("iframe").getBoundingClientRect();
    return { x: r.left, y: r.top };
  })()`);
  for (const type of ["mousePressed", "mouseReleased"])
    await send("Input.dispatchMouseEvent", {
      type,
      x: frameOrigin.x + cardPoint.x,
      y: frameOrigin.y + cardPoint.y,
      button: "left",
      clickCount: 1,
    });
  await poll(
    () => inFrame('!document.querySelector(".import-directory").hidden'),
    "open import card",
  );
  assert.equal(await inFrame("document.activeElement.textContent"), "浏览");
  assert.equal(
    await inFrame(
      'document.querySelector(".import-directory input").getBoundingClientRect().height',
    ),
    36,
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
  assert.deepEqual(
    await inFrame(
      '[...document.querySelectorAll("nav button")].map(b => b.textContent)',
    ),
    ["仪表盘", "控制台", "模组插件", "玩家管理", "备份恢复"],
  );
  await inFrame(
    '[...document.querySelectorAll("nav button")].find(b=>b.textContent==="玩家管理").click();void 0',
  );
  await poll(
    () =>
      inFrame(
        '[...document.querySelectorAll("button")].some(b=>b.disabled && b.textContent==="查询在线玩家")',
      ),
    "stopped player management",
  );
  await inFrame(
    '[...document.querySelectorAll("nav button")].find(b=>b.textContent==="仪表盘").click();void 0',
  );
  await poll(
    () => inFrame('document.body.innerText.includes("保存启动设置")'),
    "dashboard ready",
  );
  await inFrame(
    '[...document.querySelectorAll("button")].find(b=>b.innerText==="工作台设置").click();void 0',
  );
  await poll(
    () => inFrame('document.body.innerText.includes("关联本机客户端")'),
    "paired client management",
  );
  await inFrame(
    '[...document.querySelectorAll("button")].find(b=>b.innerText==="仪表盘").click();void 0',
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
  const icon = await fs.readFile(
    new URL("../frontend/src/assets/covers/command_block.png", import.meta.url),
  );
  assert.equal(
    await inFrame('document.querySelector(".command-block").src'),
    "data:image/png;base64," + icon.toString("base64"),
  );
  const palette = `["--bg","--surface","--border","--text","--muted","--accent","--accent-ink","--shell-rail"].map(k=>getComputedStyle(document.documentElement).getPropertyValue(k).trim()).join("|")`;
  const originalAppearance = await run(
    "({...document.documentElement.dataset})",
  );
  for (const theme of ["dark", "light"]) {
    for (const biome of [
      "forest",
      "cherry",
      "desert",
      "snow",
      "nether",
      "end",
    ]) {
      await run(
        `Object.assign(document.documentElement.dataset,${JSON.stringify({ theme, biome })});void 0`,
      );
      const hostPalette = await run(palette);
      await poll(
        async () => (await inFrame(palette)) === hostPalette,
        `${theme} ${biome} palette`,
      );
      if (theme === "light" && biome === "snow") {
        await fs.writeFile(
          path.join(dir, "light-snow.png"),
          Buffer.from((await send("Page.captureScreenshot")).data, "base64"),
        );
      }
    }
  }
  await run(
    `Object.assign(document.documentElement.dataset,${JSON.stringify(originalAppearance)});void 0`,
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
    '[...document.querySelectorAll("button")].find(b=>b.innerText==="客户端模式").click();void 0',
  );
  await poll(
    () =>
      run(
        '!!document.querySelector(".app-shell") && !document.querySelector("iframe")',
      ),
    "player return",
  );
  await poll(
    () => run('!!document.querySelector(".launch-landscape")'),
    "player home rendered",
  );
  await run(
    "new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))",
  );
  await fs.writeFile(
    path.join(dir, "player.png"),
    Buffer.from((await send("Page.captureScreenshot")).data, "base64"),
  );
  await run('document.querySelector(".sidebar a[href=\'#settings\']").click();void 0');
  await poll(() => run('location.hash === "#settings"'), "player settings");
  await run(
    '[...document.querySelectorAll("button")].find(b=>b.innerText==="服主端模式").click();void 0',
  );
  await poll(
    () => inFrame('document.body.innerText.includes("保存启动设置")'),
    "reopen",
  );
  async function navigate(label) {
    const target = JSON.stringify(label);
    await poll(
      () =>
        inFrame(`(() => {
      if (document.querySelector("h1")?.innerText === ${target}) return true;
      [...document.querySelectorAll("nav button, .server-tools button")].find(b => b.innerText === ${target})?.click();
      return false;
    })()`),
      "navigate to " + label,
    );
  }
  await navigate("模组插件");
  await poll(
    () => inFrame('document.body.innerText.includes("查询命令归属")'),
    "plugin commands",
  );
  await navigate("仪表盘");
  await navigate("服务日志");
  await poll(
    () =>
      inFrame(`(() => {
    if (document.body.innerText.includes("无运行中 JVM")) return true;
    [...document.querySelectorAll("button")].find(b => b.innerText === "采样并对比上次正常运行")?.click();
    return false;
  })()`),
    "stopped JVM diagnostics",
  );
  await navigate("控制台");
  await poll(
    () => inFrame('!!document.querySelector("pre[aria-label]")'),
    "console",
  );
  await inFrame(`const search = document.querySelector(".field input");
    search.value = "保留搜索"; search.dispatchEvent(new Event("input")); void 0`);
  for (let i = 0; i < 10; i++) {
    await run(
      '[...document.querySelectorAll("button")].find(b=>b.innerText==="客户端模式").click();void 0',
    );
    await poll(
      () =>
        run(
          'location.hash === "#settings" && !!document.querySelector(".app-shell") && !document.querySelector("iframe")',
        ),
      "player mode",
    );
    await run(
      '[...document.querySelectorAll("button")].find(b=>b.innerText==="服主端模式").click();void 0',
    );
    await poll(
      () =>
        inFrame(
          'document.querySelector(".field input")?.value==="保留搜索" && document.querySelector("h1")?.innerText==="控制台"',
        ),
      "console draft",
    );
  }
  const clickButton = (label) =>
    run(
      `[...document.querySelectorAll("button")].find(b => b.getAttribute("aria-label") === ${JSON.stringify(label)} || b.innerText === ${JSON.stringify(label)}).click();void 0`,
    );
  await clickButton("套件管理");
  await poll(
    () =>
      run(
        '!!document.querySelector(".suite-install") && !document.querySelector("iframe")',
      ),
    "management without iframe",
  );
  const started = performance.now();
  await clickButton("停用套件");
  const retirement = await poll(
    () => run('document.querySelector(".suite-error")?.textContent'),
    "immediate retirement",
    40,
  );
  assert.equal(retirement, "套件已停用。");
  const retireMs = Math.round(performance.now() - started);
  assert.equal((await invoke("suite_info")).installed, false);
  async function openManagementFromPlayer() {
    await clickButton("客户端模式");
    await poll(
      () => run('!!document.querySelector(".app-shell")'),
      "player after retirement",
    );
    await run(
      'document.querySelector(".app-shell button[aria-label=套件管理]").click();void 0',
    );
  }
  await openManagementFromPlayer();
  await poll(
    async () => (await host()).includes("选择官方套件"),
    "player-side suite management",
  );
  assert.equal(await run("!!document.querySelector('iframe')"), false);
  await invoke("suite_install_local", { path: legacyPackage || pkg });
  if (legacyPackage) {
    // The old package hasn't been opened. Switching packs from here must
    // leave its manager dormant and succeed immediately.
    await invoke("suite_install_local", { path: pkg });
  }
  await openManagementFromPlayer();
  await poll(
    async () => (await host()).includes("安装其他版本"),
    "installed on management page",
  );
  assert.equal(await run("!!document.querySelector('iframe')"), false);
  await clickButton("服主端模式");
  await poll(
    () =>
      inFrame(
        'document.querySelector("#server").textContent.includes("测试工作台")',
      ),
    "servers retained after reactivation",
  );
  await clickButton("套件管理");
  await poll(
    () => run('!!document.querySelector(".suite-install")'),
    "management again",
  );
  if (legacyPackage) {
    // Retire the now-active new manager while replacing its package.
    await invoke("suite_install_local", { path: legacyPackage });
  }
  let activeLegacyMs = null;
  if (legacyPackage && process.argv.includes("--wait-legacy")) {
    await clickButton("服主端模式");
    await poll(
      () =>
        inFrame(
          'document.querySelector("#server").textContent.includes("测试工作台")',
        ),
      "previous manager opened",
    );
    await clickButton("套件管理");
    await poll(
      () =>
        run(
          '!!document.querySelector(".suite-install") && !document.querySelector("iframe")',
        ),
      "previous manager unmounted",
    );
    const legacyStart = performance.now();
    await run(`window.legacySwitch = null;
      window.__TAURI_INTERNALS__.invoke("suite_install_local", {path: ${JSON.stringify(pkg)}})
        .then(value => window.legacySwitch = { value }, error => window.legacySwitch = { error });
      void 0`);
    const result = await poll(
      () => run("window.legacySwitch"),
      "automatic wait for previous manager",
      620,
    );
    assert.ok(result.value, JSON.stringify(result));
    activeLegacyMs = Math.round(performance.now() - legacyStart);
  }
  await fs.writeFile(
    path.join(dir, "suite-lifecycle.json"),
    JSON.stringify({
      retireMs,
      previousPackage: !!legacyPackage,
      activeLegacyMs,
    }),
  );
  console.log(
    "PASS immediate retirement in " +
      retireMs +
      " ms, player-side management, version switch and preserved servers",
  );
  console.log(
    "PASS plugin view, on-demand diagnostics and console draft across ten mode switches",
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
