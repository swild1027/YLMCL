import { verifyDualUpgrade } from "./dual-upgrade-window.mjs";
import {checkCreationTask} from "./server-creation-task-window.mjs";
import {checkExtensionManager} from "./server-extension-manager-window.mjs";
import { checkExtensionDownload, checkExtensionBrowsing } from "./server-extension-download-window.mjs";
import { spawn, execFile } from "node:child_process";
import { promisify } from "node:util";
import fs from "node:fs/promises";
import path from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import assert from "node:assert/strict";
import net from "node:net";
import { checkCatalogNavigation } from "./server-catalog-navigation.mjs";
import {
  buildTerminalFixture,
  checkJvmEditor,
  checkTerminal,
} from "./server-terminal-window.mjs";
import { checkPanelWorkspace } from "./server-panel-window.mjs";
import { checkDuty } from "./server-duty-window.mjs";
import { checkConfigBackup } from "./server-config-backup-window.mjs";
import { checkOnlinePoints } from "./server-online-points-window.mjs";
import { checkAssetParts } from "./server-asset-parts-window.mjs";
const [exe, pkg, scratch] = process.argv.slice(2);
const liveCatalog = process.argv.includes("--live-catalog");
const workspaceHomeOnly = process.argv.includes("--workspace-home-only");
let fixtureJar = process.env.YLMCL_TEST_FIXTURE_JAR;
const fixtureJava = process.env.YLMCL_TEST_FIXTURE_JAVA;
const terminalRegression = process.argv.includes("--terminal-regression");
assert.equal(
  Boolean(fixtureJar || terminalRegression),
  Boolean(fixtureJava),
  "configure both JVM test inputs",
);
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
if (terminalRegression)
  fixtureJar = await buildTerminalFixture(fixtureJava, dir);
await new Promise((r) => s.listen(0, "127.0.0.1", r));
const port = s.address().port;
await new Promise((r) => s.close(r));
console.log(dir);
const child = spawn(
  exe,
  [
    "--data-dir=" + data,
    "--webview-data-dir=" + path.join(dir, "profile"),
    ...(workspaceHomeOnly ? [] : ["--server-console"]),
  ],
  {
    windowsHide: true,
    env: {
      ...process.env,
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: "--remote-debugging-port=" + port +
        (process.argv.includes("--software-render") ? " --disable-gpu" : ""),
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
    method === "Page.captureScreenshot" ? 20000 : 5000,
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
async function verifyWindow() {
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
  if (workspaceHomeOnly) {
    await poll(()=>run('!!document.querySelector(".sidebar")'),"fresh ordinary launch");
    await invoke("suite_install_local",{path:pkg});
    await run("location.reload();void 0");
    await poll(()=>run('!!document.querySelector(".server-tab")'),"installed switch");
    for (const name of ["初始服","第二台服"]) {
      const root=path.join(dir,name);
      await fs.mkdir(root);
      await fs.writeFile(path.join(root,"server.properties"),"motd=workspace fixture");
      await invoke("suite_request",{request:{op:"register",root}});
    }
    await run('document.querySelector(".server-tab").click();void 0');
    await poll(()=>inFrame('document.querySelector("h1")?.textContent==="我的服务器"'),"first fleet entry");
    await inFrame('(()=>{const picker=document.querySelector("#server");picker.selectedIndex=1;picker.dispatchEvent(new Event("change"));})()');
    await poll(()=>inFrame('document.querySelector("h1")?.textContent==="运行概况"'),"selected server overview");
    if (process.argv.includes("--dual-upgrade")) await verifyDualUpgrade({dir,port,invoke,inFrame});
    await inFrame('show("startup");void 0');
    await poll(()=>inFrame('!!document.querySelector(".jvm-toolbar")'),"edit view");
    await run('location.replace(location.pathname+"?cold=operator");void 0');
    await poll(()=>inFrame('document.querySelector("h1")?.textContent==="我的服务器" && document.querySelector(".server-fleet")?.textContent.includes("上次管理")'),"cold launch returns to fleet, not editor");
    assert.ok(await run('!document.querySelector(".sidebar") && !performance.getEntriesByType("resource").some(r=>r.name.includes("/PlayerWorkspace-"))'));
    await run('document.querySelector(".workspace-nav button").click();void 0');
    await poll(()=>run('!!document.querySelector(".sidebar")'),"player is mounted");
    await run('location.hash="settings"; void 0');
    await run('location.replace(location.pathname+"?cold=player");void 0');
    await poll(()=>run('!!document.querySelector(".sidebar") && !location.hash.includes("settings") && !document.querySelector("iframe")'),"ordinary player home");
    console.log("PASS native cold workspace selection, no player chunk on operator startup, multi-server home and remembered target");
    return;
  }
  const host = () => run('document.body?.innerText ?? ""');
  await poll(async () => (await host()).includes("载入此模块"), "direct launch");
  const skin = await run(`(async () => {
    const png = new Uint8Array(await (await fetch("/minecraft/steve.png")).arrayBuffer());
    const target = {kind:"offline"};
    const headers = {"x-appearance":encodeURIComponent(JSON.stringify({target,model:"classic"}))};
    const result = await window.__TAURI_INTERNALS__.invoke("update_appearance", png, {headers});
    const image = new Image();
    image.crossOrigin = "anonymous";
    image.src = "http://raster.localhost/" + result.image_digest;
    await image.decode();
    const canvas = document.createElement("canvas");
    const ctx = canvas.getContext("2d");
    ctx.drawImage(image,0,0);
    ctx.getImageData(0,0,1,1);
    const restored = await window.__TAURI_INTERNALS__.invoke("get_appearance", {target});
    await window.__TAURI_INTERNALS__.invoke("update_appearance", new Uint8Array(), {headers});
    return {width:image.naturalWidth, same:restored.image_digest===result.image_digest, embedded:Object.hasOwn(restored,"png")};
  })()`);
  assert.deepEqual(skin, {width:64, same:true, embedded:false});
  const capture = async (name) =>
    fs.writeFile(
      path.join(dir, name + ".png"),
      Buffer.from((await send("Page.captureScreenshot")).data, "base64"),
    );
  assert.equal((await invoke("suite_info")).installed, false);
  assert.equal(await run('!!document.querySelector(".workspace-nav .server-tab")'), false);
  assert.equal(await run('!!document.querySelector("iframe")'), false);
  await send("Emulation.setDeviceMetricsOverride", {
    width: 1280,
    height: 820,
    deviceScaleFactor: 1,
    mobile: false,
  });
  await run(
    "new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))",
  );
  await fs.writeFile(
    path.join(dir, "extensions.png"),
    Buffer.from((await send("Page.captureScreenshot")).data, "base64"),
  );
  await send("Emulation.clearDeviceMetricsOverride");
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
    await poll(()=>inFrame("innerWidth==="+width),"iframe viewport follows the native window");
    const layout = await inFrame(`(() => {
      const cards = [...document.querySelectorAll(".library-card")];
      return { columns: new Set(cards.map(card=>card.offsetLeft)).size, count:cards.length,
        importClosed: document.querySelector(".import-directory").hidden,
        fits: document.querySelector("main").scrollWidth <= document.querySelector("main").clientWidth };
    })()`);
    assert.equal(layout.count,3);
    assert.equal(layout.importClosed,true);
    assert.equal(layout.fits,true);
    assert.ok(width>620 ? layout.columns>=2 : layout.columns===1,JSON.stringify({width,layout}));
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
  if(process.argv.includes("--creation-task-only")){
    await checkCreationTask({inFrame,invoke,poll,capture,data});return;
  }
  if(process.argv.includes("--extension-manager-only")){
    await checkExtensionManager({inFrame,invoke,poll,capture,dir,data,viewport:width=>send("Emulation.setDeviceMetricsOverride",{width,height:760,deviceScaleFactor:1,mobile:false})});return;
  }
  if (process.argv.includes("--catalog-scroll-only")) {
    const focusSearch = async () => {
      const [x,y]=await inFrame('(()=>{const e=document.querySelector(".catalog-search-term input");e.scrollIntoView({block:"nearest"});const r=e.getBoundingClientRect();return [r.left+r.width/2,r.top+r.height/2]})()');
      const origin=await run('(()=>{const r=document.querySelector("iframe").getBoundingClientRect();return [r.left,r.top]})()');
      for(const type of ["mousePressed","mouseReleased"])await send("Input.dispatchMouseEvent",{type,x:x+origin[0],y:y+origin[1],button:"left",clickCount:1});
    };
    await checkExtensionBrowsing({inFrame,poll,capture,focusSearch,viewport:width=>send("Emulation.setDeviceMetricsOverride",{width,height:740,deviceScaleFactor:1,mobile:false})});return;
  }
  if (process.argv.includes("--extension-download-only")) {
    await checkExtensionDownload({inFrame,invoke,poll,capture,dir,data,viewport:width=>send("Emulation.setDeviceMetricsOverride",{width,height:760,deviceScaleFactor:1,mobile:false})});
    return;
  }
  if (process.argv.includes("--asset-parts-only")) {
    const hover = async (selector) => {
      const origin = await run('(() => {const r=document.querySelector("iframe").getBoundingClientRect();return [r.left,r.top]})()');
      const pos = await poll(()=>inFrame(`(async () => {
        const b=document.querySelector(${JSON.stringify(selector)});
        b.scrollIntoView({block:"nearest"});
        await new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)));
        const r=b.getBoundingClientRect(), x=r.left+r.width/2, y=r.top+r.height/2;
        return b.contains(document.elementFromPoint(x,y)) ? [x,y] : null;
      })()`),"hover target is visible and stable");
      await send("Input.dispatchMouseEvent",{type:"mouseMoved",x:origin[0]+pos[0],y:origin[1]+pos[1]});
    };
    const escape = async () => {
      for (const type of ["keyDown","keyUp"])
        await send("Input.dispatchKeyEvent",{type,key:"Escape",code:"Escape",windowsVirtualKeyCode:27});
    };
    await checkAssetParts({inFrame,invoke,poll,capture,dir,hover,escape,viewport:width=>send("Emulation.setDeviceMetricsOverride",{width,height:740,deviceScaleFactor:1,mobile:false})});
    await send("Emulation.setDeviceMetricsOverride",{width:1000,height:740,deviceScaleFactor:1,mobile:false});
    await run('location.hash="settings?section=defaults";void 0');
    const point = await poll(() => run(`(() => {
      const b = [...document.querySelectorAll(".launch-segments button")].find(n => n.textContent==="固定额度" && !n.disabled);
      if (!b) return null;
      b.scrollIntoView({block:"nearest"});const r=b.getBoundingClientRect(); return {x:r.left+r.width/2,y:r.top+r.height/2};
    })()`), "open real player memory settings");
    await send("Input.dispatchMouseEvent",{type:"mouseMoved",...point});
    assert.match(await poll(() => run('document.querySelector(".action-hint-popup:popover-open")?.textContent'),"player memory help"),/6144 MiB/);
    await capture("玩家端内存策略");
    await escape();
    await poll(() => run('!document.querySelector(".action-hint-popup:popover-open")'),"dismiss player hint");
    return;
  }
  if (process.argv.includes("--online-points-only")) {
    const viewport = width => width ? send("Emulation.setDeviceMetricsOverride",{width,height:740,deviceScaleFactor:1,mobile:false})
      : send("Emulation.clearDeviceMetricsOverride");
    await checkOnlinePoints({inFrame,invoke,poll,capture,dir,viewport});
    return;
  }
  if(process.argv.includes("--panel-regression")) await checkPanelWorkspace({inFrame,invoke,poll,capture,dir,data});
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
  if (fixtureJar) await fs.copyFile(fixtureJar, path.join(root, "server.jar"));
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
    () =>
      inFrame('Boolean(document.querySelector(".cockpit-actions .primary"))'),
    "registered overview",
  );
  assert.deepEqual(
    await inFrame(
      '[...document.querySelectorAll("aside nav button")].map(b => b.textContent)',
    ),
    ["运行", "玩家", "配置与扩展", "备份","下载中心"],
  );
  assert.deepEqual(
    await inFrame(
      '[...document.querySelectorAll(".cockpit-telemetry dd")].map(node => node.textContent)',
    ),
    ["—", "—", "—"],
  );
  await inFrame(
    '[...document.querySelectorAll("nav button")].find(b=>b.textContent==="配置与扩展").click();void 0',
  );
  await poll(
    () =>
      inFrame(
        'document.querySelector("#content textarea")?.value.trim() === "motd=test"',
      ),
    "original configuration read",
  );
  await inFrame(
    '[...document.querySelectorAll("nav button")].find(b=>b.textContent==="备份").click();void 0',
  );
  await poll(()=>inFrame('document.querySelector("h1").textContent==="世界回退点"'),"checkpoint context");
  await inFrame('[...document.querySelectorAll("#section-nav button")].find(b=>b.textContent==="整服备份").click();void 0');
  await poll(
    () => inFrame('document.body.innerText.includes("还没有备份。")'),
    "backup context",
  );
  await inFrame(
    '[...document.querySelectorAll("nav button")].find(b=>b.textContent==="运行").click();void 0',
  );
  await poll(
    () => inFrame('!!document.querySelector(".cockpit-actions .primary")'),
    "back to cockpit",
  );
  if (fixtureJava) {
    await inFrame('[...document.querySelectorAll("aside nav button")].find(b=>b.textContent==="配置与扩展").click();void 0');
    await inFrame(
      '[...document.querySelectorAll("nav button")].find(b=>b.textContent==="启动参数").click();void 0',
    );
    await poll(
      () => inFrame('!!document.querySelector("#content input")'),
      "startup settings",
    );
    if (terminalRegression) await checkJvmEditor({ inFrame, capture });
    await inFrame(`(() => {
      const set = (input, value) => {
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(input,value);
        input.dispatchEvent(new Event("input",{bubbles:true}));
      };
      set(document.querySelector("#content .path-field-input input"), ${JSON.stringify(fixtureJava)});
      set([...document.querySelectorAll("label.field")].find(n=>n.textContent.includes("服务端 JAR 文件名")).querySelector("input"), "server.jar");
    })()`);
    await inFrame('[...document.querySelectorAll("#content button")].find(b=>b.textContent==="保存启动设置").click();void 0');
    await poll(async () => {
      const notice = await inFrame(
        'document.querySelector("#notice").textContent',
      );
      if (notice && notice !== "启动设置已保存") throw Error(notice);
      return notice === "启动设置已保存";
    }, "startup settings saved");
    await inFrame(
      '[...document.querySelectorAll("nav button")].find(b=>b.textContent==="运行").click();void 0',
    );
    await poll(
      () => inFrame('!!document.querySelector(".cockpit-actions .primary")'),
      "cockpit ready",
    );
    await inFrame(
      'document.querySelector(".cockpit-actions .primary").click();void 0',
    );
    await poll(
      () =>
        inFrame(
          'document.querySelector(".runtime-state").dataset.state==="running"',
        ),
      "test JVM ready",
    );
    assert.equal(
      await inFrame(
        'document.querySelector(".cockpit-actions .danger").textContent',
      ),
      "保存并停服",
    );
    await fs.writeFile(
      path.join(dir, "cockpit-running.png"),
      Buffer.from((await send("Page.captureScreenshot")).data, "base64"),
    );
    let rawLogs;
    if (terminalRegression) {
      const cpuSample = async () => {
        for (const c of ctx.slice().reverse()) {
          if (!c.auxData?.isDefault) continue;
          try {
            if (!await run('!!document.querySelector(".raw-terminal")', c.id, c.sessionId)) continue;
            await send("Performance.enable", {timeDomain:"threadTicks"}, c.sessionId);
            const {metrics}=await send("Performance.getMetrics",{},c.sessionId);
            return metrics.find(m=>m.name==="TaskDuration").value;
          } catch { /* Try the live renderer context, not a detached page. */ }
        }
        return null;
      };
      await checkTerminal({ inFrame, poll, capture, cpuSample });
      rawLogs = await inFrame(
        '[...document.querySelectorAll(".raw-transcript p")].map(node => node.textContent)',
      );
      await inFrame(
        '[...document.querySelectorAll("nav button")].find(b=>b.textContent==="运行").click();void 0',
      );
      await poll(
        () => inFrame('!!document.querySelector(".cockpit-actions .danger")'),
        "return to running cockpit",
      );
    }
    await inFrame(
      'document.querySelector(".cockpit-actions .danger").click();void 0',
    );
    await poll(
      () =>
        inFrame(
          'document.querySelector(".runtime-state").dataset.state==="stopped"',
        ),
      "test JVM stopped",
    );
    if (terminalRegression) {
      assert.equal(rawLogs.length, 2);
      assert.match(
        await fs.readFile(rawLogs[0], "utf8"),
        /Property: Hello World/,
      );
      assert.match(
        await fs.readFile(rawLogs[1], "utf8"),
        /\x1b\[31m\[Server\/WARN\]/,
      );
      await poll(
        async () =>
          (await fs.readFile(rawLogs[1], "utf8")).endsWith(
            "stderr on exit without newline",
          ),
        "raw EOF logged",
      );
      console.log(
        "PASS JVM tokens reached Java and original stdout/stderr are complete",
      );
    }
    assert.equal(
      await inFrame(
        'document.querySelector(".cockpit-actions .primary").textContent',
      ),
      "启动服务器",
    );
  }
  if (process.argv.includes("--config-backup-regression")) {
    await checkConfigBackup({ inFrame, poll, capture, root });
    await inFrame(
      '[...document.querySelectorAll("nav button")].find(b=>b.textContent==="运行").click();void 0',
    );
    await poll(
      () => inFrame('!!document.querySelector(".observations")'),
      "return from the timeline",
    );
  }
  if(process.argv.includes("--duty-regression")) await checkDuty({inFrame,poll,capture,dir});
  await inFrame(
    '[...document.querySelectorAll("aside nav button")].find(b=>b.textContent==="玩家").click();void 0',
  );
  await poll(
    () =>
      inFrame(
        '[...document.querySelectorAll("button")].some(b=>b.disabled && b.textContent==="查询在线玩家")',
      ),
    "stopped player management",
  );
  await inFrame(
    '[...document.querySelectorAll("nav button")].find(b=>b.textContent==="运行").click();void 0',
  );
  await poll(
    () =>
      inFrame('Boolean(document.querySelector(".cockpit-actions .primary"))'),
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
    '[...document.querySelectorAll("button")].find(b=>b.innerText==="运行").click();void 0',
  );
  await poll(
    () =>
      inFrame('Boolean(document.querySelector(".cockpit-actions .primary"))'),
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
  assert.equal(await inFrame('!!document.querySelector(".observations")'),true);
  const palette = `["--bg","--surface","--border","--text","--muted","--accent","--accent-ink","--shell-rail"].map(k=>getComputedStyle(document.documentElement).getPropertyValue(k).trim()).join("|")`;
  const originalAppearance = await run(
    "({...document.documentElement.dataset})",
  );
  const operatorPalettes = new Map();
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
      const hostPalette = await run(palette.replace("getComputedStyle(document.documentElement)", 'getComputedStyle(document.querySelector(".suite-shell"))'));
      const playerPalette = await run(palette);
      assert.notEqual(hostPalette, playerPalette, "operator and player must retain distinct identities");
      if (operatorPalettes.has(theme)) assert.equal(hostPalette, operatorPalettes.get(theme));
      else operatorPalettes.set(theme, hostPalette);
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
  assert.notEqual(operatorPalettes.get("light"), operatorPalettes.get("dark"));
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
  await run(
    "document.querySelector(\".sidebar a[href='#settings']\").click();void 0",
  );
  await poll(() => run('location.hash === "#settings"'), "player settings");
  await run(
    '[...document.querySelectorAll("button")].find(b=>b.innerText==="服主端模式").click();void 0',
  );
  await poll(
    () =>
      inFrame('Boolean(document.querySelector(".cockpit-actions .primary"))'),
    "reopen",
  );
  async function navigate(label) {
    const target = JSON.stringify(label);
    await poll(
      () =>
        inFrame(`(() => {
      if (document.querySelector("h1")?.innerText === ${target}) return true;
      [...document.querySelectorAll("nav button")].find(b => b.innerText === ${target})?.click();
      return false;
    })()`),
      "navigate to " + label,
    );
  }
  await inFrame('[...document.querySelectorAll("aside nav button")].find(b=>b.textContent==="配置与扩展").click();void 0');
  await navigate("模组插件");
  await poll(
    () => inFrame('!!document.querySelector(".extension-filter input")'),
    "plugin commands",
  );
  await inFrame('document.querySelector("aside nav button").click();void 0');
  await navigate("维护与交班");
  await poll(
    () =>
      inFrame(`(() => {
    if (document.body.innerText.includes("无运行中 JVM")) return true;
    [...document.querySelectorAll("button")].find(b => b.innerText === "采样并对比上次正常运行")?.click();
    return false;
  })()`),
    "stopped JVM diagnostics",
  );
  await inFrame('document.querySelector("aside nav button").click();void 0');
  await navigate("终端");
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
          'document.querySelector(".field input")?.value==="保留搜索" && document.querySelector("h1")?.innerText==="终端"',
        ),
      "console draft",
    );
  }
  const clickButton = (label) =>
    run(
      `[...document.querySelectorAll("button")].find(b => b.getAttribute("aria-label") === ${JSON.stringify(label)} || b.innerText === ${JSON.stringify(label)}).click();void 0`,
    );
  await clickButton("扩展与模块");
  await poll(
    () => run('!!document.querySelector(".extension-drawer[open]")'),
    "extensions drawer",
  );
  const started = performance.now();
  await clickButton("停用套件");
  const retirement = await poll(
    () => run('document.querySelector(".extension-feedback")?.textContent'),
    "immediate retirement",
    40,
  );
  assert.match(retirement, /套件已停用/);
  const retireMs = Math.round(performance.now() - started);
  assert.equal((await invoke("suite_info")).installed, false);
  assert.equal(await run('!!document.querySelector(".workspace-nav .server-tab")'), false);

  const activateAndReload = async (bundle) => {
    await invoke("suite_install_local", { path: bundle });
    await run("location.reload();void 0");
    await poll(
      () => run('!!document.querySelector(".server-tab")'),
      "installed server tab",
    );
    await run('location.hash = "#home";void 0');
    await poll(
      () =>
        run(
          '!!document.querySelector(".app-shell") && !document.querySelector(".extension-drawer")',
        ),
      "client mode",
    );
  };
  await activateAndReload(legacyPackage || pkg);
  if (legacyPackage) await activateAndReload(pkg);
  await clickButton("服主端模式");
  await poll(
    () =>
      inFrame(
        'document.querySelector("#server").textContent.includes("测试工作台")',
      ),
    "servers retained after reactivation",
  );
  let activeLegacyMs = null;
  if (legacyPackage && process.argv.includes("--wait-legacy")) {
    await clickButton("客户端模式");
    await poll(
      () => run('!document.querySelector("iframe")'),
      "unmounted before replacing",
    );
    await activateAndReload(legacyPackage);
    await clickButton("服主端模式");
    await poll(
      () =>
        inFrame(
          'document.querySelector("#server").textContent.includes("测试工作台")',
        ),
      "previous manager opened",
    );
    await clickButton("客户端模式");
    await poll(
      () => run('!document.querySelector("iframe")'),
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
}
try {
  await verifyWindow();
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
