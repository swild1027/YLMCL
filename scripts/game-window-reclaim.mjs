import { verifyStartupDefaultsWindow } from "./startup-defaults-window.mjs";
import {verifyRepairJourney} from "./repair-journey-window.mjs";
import { withTestWindow } from "./window-fixture.mjs";
import assert from "node:assert/strict";
import { execFile, spawn } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs/promises";
import net from "node:net";
import path from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { promisify } from "node:util";

const [exe, jdk, scratch, mode = "close", journey] = process.argv.slice(2);
if (![exe, jdk, scratch].every((v) => v && path.isAbsolute(v)))
  throw Error("Expected absolute launcher, JDK and scratch paths");
assert.ok(["close", "keep", "early-exit", "slow"].includes(mode));
const exec = promisify(execFile);
await withTestWindow(scratch, runWindow);

async function runWindow(dir) {
const source = path.join(dir, "pack");
const base = path.join(source, "Client/.minecraft/versions/base");
await fs.mkdir(base, { recursive: true });
const probe = path.join(dir, "WindowProbe.java");
await fs.writeFile(
  probe,
  `public class WindowProbe {
    public static void main(String[] a) throws Exception {
      System.out.println("WINDOW_PROBE_LOADING");
      if ("startup-defaults".equals(System.getProperty("ylmcl.probe"))) {
        System.out.println("STARTUP_PROBE_JAVA "+System.getProperty("java.home"));
        for (int i=0; i+1<a.length; i++)
          if (a[i].equals("--width") || a[i].equals("--height")) System.out.println("STARTUP_PROBE_ARG " + a[i]+" "+a[i+1]);
        System.out.println("STARTUP_PROBE_FULLSCREEN "+java.util.Arrays.asList(a).contains("--fullscreen"));
        System.out.println("STARTUP_PROBE_ORDER "+String.join(",",java.nio.file.Files.readAllLines(java.nio.file.Path.of("startup-order.txt"))));
        for (String arg : java.lang.management.ManagementFactory.getRuntimeMXBean().getInputArguments())
          if (arg.startsWith("-Xmx")) System.out.println("STARTUP_PROBE_HEAP " + arg);
      }
      Thread.sleep(${mode === "slow" ? 23500 : 6000});
      ${mode === "early-exit" ? 'System.err.println("WINDOW_PROBE_FAILED"); System.exit(7);' : `
      javax.swing.SwingUtilities.invokeAndWait(() -> {
        var window = new javax.swing.JFrame("startup-defaults".equals(System.getProperty("ylmcl.probe")) ? "Minecraft" : "Minecraft - delayed window fixture");
        window.setSize(400, 260);
        window.setLocationRelativeTo(null);
        window.setVisible(true);
      });
      System.out.println("WINDOW_PROBE_VISIBLE " + System.currentTimeMillis());
      Thread.sleep(2500);
      if ("startup-defaults".equals(System.getProperty("ylmcl.probe"))) {
        javax.swing.SwingUtilities.invokeAndWait(() -> System.out.println("STARTUP_PROBE_MAXIMIZED " +
          ((java.awt.Frame.getFrames()[0].getExtendedState() & java.awt.Frame.MAXIMIZED_BOTH) == java.awt.Frame.MAXIMIZED_BOTH)));
      }
      Thread.sleep(2500);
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
const clientJourney = journey === "client-engineering";
const mod = path.join(source,"Client/.minecraft/mods/probe-hud.jar");
if (clientJourney) {
  await fs.mkdir(path.dirname(mod),{ recursive:true });
  await fs.writeFile(path.join(dir,"fabric.mod.json"), JSON.stringify({schemaVersion:1,id:"probe-hud",version:"1.0.0",name:"Probe HUD",environment:"client"}));
  await exec(path.join(jdk,"bin/jar.exe"),["cf",mod,"-C",dir,"fabric.mod.json"],{windowsHide:true});
}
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
await fs.mkdir(path.join(dir,"data"));
await fs.writeFile(path.join(dir,"data/version-scan.json"),JSON.stringify({schema_version:1,automatic_started_unix_ms:1}));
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
const closedHost = new Promise((done) => child.once("close", done));
let launchError;
child.once("error", (error) => { launchError = error; });
async function until(read, label) {
  const deadline=performance.now()+45000;
  let lastError;
  while(performance.now()<deadline) {
    if (launchError) throw launchError;
    if (child.exitCode !== null) throw Error("Launcher exited during " + label);
    try {
      const value=await read();
      if(value) return value;
    } catch(cause) { lastError=cause; }
    await sleep(150);
  }
  throw Error("Timeout waiting for " + label + (lastError ? ": " + lastError.message : ""));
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
      if (ws.readyState !== WebSocket.OPEN) { reject(Error("debugger socket is closed")); return; }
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
        pack: { path: zip, name: "窗口回收测试", java, ...(clientJourney ? {keep_repair_materials:true} : {}) },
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
  if (journey === "startup-defaults") {
    await verifyStartupDefaultsWindow({invoke,evaluate,screenshot,until,instance,java,zip,dir});
  }
  if (clientJourney) {
    const game = await fs.realpath(instance.game_dir);
    const within = path.relative(await fs.realpath(dir), game);
    assert.ok(within && !within.startsWith("..") && !path.isAbsolute(within));
    const resource = path.join(game,"mods/probe-hud.jar");
    const before = await fs.readFile(resource);
    const local = await invoke("play_checklist",{instanceId:instance.id});
    const hud = local.mods.find((m)=>m.id==="probe-hud");
    assert.equal(hud?.sha1,createHash("sha1").update(before).digest("hex"));
    assert.equal(hud.client_only,true);
    const snapshot=JSON.stringify(local);
    for(const privateValue of [game, instance.id, instance.identity.uuid]) assert.ok(!snapshot.includes(privateValue));
    const other={...local,mods:[]};
    const comparison = await invoke("compare_play_checklists",{local:snapshot,other:JSON.stringify(other)});
    assert.equal(comparison.client_only.length,1);
    assert.deepEqual(await fs.readFile(resource),before);
    await evaluate("location.hash = " + JSON.stringify("instances?version="+encodeURIComponent(instance.id)+"&tab=overview")+"; void 0");
    await until(()=>evaluate('Array.from(document.querySelectorAll("button")).some(b=>b.textContent==="开黑前对个单")'),"instance checklist entry");
    await evaluate('Array.from(document.querySelectorAll("button")).find(b=>b.textContent==="开黑前对个单").click(); void 0');
    await until(()=>evaluate('!!document.querySelector("dialog[open] input[type=file]")'),"checklist preview");
    const friend=path.join(dir,"friends-checklist.json");
    await fs.writeFile(friend,JSON.stringify(other));
    const dom=await send("DOM.getDocument",{});
    const picker=await send("DOM.querySelector",{nodeId:dom.root.nodeId,selector:"dialog[open] input[type=file]"});
    await send("DOM.setFileInputFiles",{nodeId:picker.nodeId,files:[friend]});
    await until(()=>evaluate('document.querySelector("dialog[open]")?.textContent.includes("只有你的清单列出 probe-hud")'),"native read-only comparison");
    await screenshot("friends-checklist.png");
    await evaluate('document.querySelector(\'dialog[open] button[aria-label="关闭对话框"]\').click(); void 0');
    await fs.rename(resource,path.join(dir,"removed-probe-hud.jar"));
    await fs.rename(zip,path.join(dir,"original-moved.zip"));
    const preview=await invoke("pack_repair_preview",{instanceId:instance.id});
    assert.deepEqual(preview.missing,["mods/probe-hud.jar"]);
    const confirmation={instanceId:instance.id,token:preview.plan_token,requestId:"windows-pack-repair"};
    assert.equal(await invoke("repair_pack_members",confirmation),1);
    assert.equal(await invoke("repair_pack_members",confirmation),1);
    assert.deepEqual(await fs.readFile(resource),before);
    const returnedArchive=path.join(dir,"original-moved.zip");
    const copyJob=await invoke("start_download",{recipe:{kind:"import_pack",request:{pack:{path:returnedArchive,name:"当时没留原包",java,keep_repair_materials:false},installer_java:null}}});
    assert.equal((await invoke("wait_download",{id:copyJob.task_id})).state,"succeeded");
    const noReserve=(await invoke("list_instances")).instances.find((i)=>i.name==="当时没留原包");
    const noReserveRoot=await fs.realpath(noReserve.game_dir);
    const relative=path.relative(await fs.realpath(dir),noReserveRoot);
    assert.ok(relative && !relative.startsWith("..") && !path.isAbsolute(relative));
    const absent=path.join(noReserveRoot,"mods/probe-hud.jar");
    await fs.rename(absent,path.join(dir,"second-hud.jar"));
    assert.deepEqual((await invoke("pack_repair_preview",{instanceId:noReserve.id})).unavailable,["mods/probe-hud.jar"]);
    await assert.rejects(invoke("pack_repair_preview",{instanceId:noReserve.id,source:path.join(dir,"second-hud.jar")}));
    const supplied=await invoke("pack_repair_preview",{instanceId:noReserve.id,source:returnedArchive});
    assert.deepEqual(supplied.missing,["mods/probe-hud.jar"]);
    assert.equal(await invoke("repair_pack_members",{instanceId:noReserve.id,source:returnedArchive,token:supplied.plan_token,requestId:"supplied-check"}),1);
    assert.deepEqual(await fs.readFile(absent),before);
    await fs.writeFile(path.join(dir,"client-journey.json"),JSON.stringify({local,comparison,preview,restored:true,resupplied:true},null,2));
  }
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
  if (journey==="workbench-audio") {
    await evaluate('location.hash="settings?section=appearance";void 0');
    await until(()=>evaluate('!!document.querySelector(".personalization input[accept=\\"audio/*\\"]")'),"music library");
    await evaluate(`{
      const input=document.querySelector('.personalization input[accept="audio/*"]');
      input.closest("details").open=true;
      const buf=new Uint8Array(44+16000),d=new DataView(buf.buffer),enc=new TextEncoder();
      for(const [at,word] of [[0,"RIFF"],[8,"WAVEfmt "],[36,"data"]])buf.set(enc.encode(word),at);
      for(const [at,num] of [[4,buf.length-8],[16,16],[24,8000],[28,16000],[40,16000]])d.setUint32(at,num,true);
      for(const [at,num] of [[20,1],[22,1],[32,2],[34,16]])d.setUint16(at,num,true);
      const transfer=new DataTransfer();transfer.items.add(new File([buf],"window-probe.wav",{type:"audio/wav"}));input.files=transfer.files;input.dispatchEvent(new Event("change",{bubbles:true}));void 0;
    }`);
    const xy=await until(()=>evaluate(`(()=>{const b=Array.from(document.querySelectorAll("button")).find(b=>b.textContent==="播放");if(!b)return null;b.scrollIntoView({block:"center"});const r=b.getBoundingClientRect();return {x:r.x+r.width/2,y:r.y+r.height/2}})()`),"music playback action");
    for(const type of ["mousePressed","mouseReleased"])await send("Input.dispatchMouseEvent",{type,...xy,button:"left",clickCount:1});
    await until(()=>evaluate('document.querySelector("audio")?.paused===false'),"playing before launch");
  }
  if(journey==="repair-journey"||journey==="repair-global")await verifyRepairJourney({port,instance,dir,task:job.task_id,invoke,until,global:journey==="repair-global"});
  let route = "#tools?instance=" + encodeURIComponent(instance.id);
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
  route=await evaluate("location.hash");
  assert.equal(new URLSearchParams(route.split("?")[1]).get("instance"),instance.id);
  assert.ok(new URLSearchParams(route.split("?")[1]).get("attempt"));
  await until(() => evaluate('document.querySelector(".runtime-launch-progress pre")?.textContent.includes("WINDOW_PROBE_LOADING")'), "visible startup log");
  assert.equal((await targets())[0]?.id, original.id);
  if(journey==="workbench-audio")await until(()=>evaluate('document.querySelector("audio")?.paused===true && !!localStorage.getItem("ylmcl:music-session")'),"paused during game");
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
    // The target inventory may omit a same-document fragment. Inspect the actual recreated page
    // and its visible instance selector rather than inferring navigation from debugger metadata.
    ws = new WebSocket(restored.webSocketDebuggerUrl);
    await new Promise((resolve,reject)=>{ws.onopen=resolve;ws.onerror=reject;});
    await until(async () => {
      const seen=await evaluate('({route:location.hash,instance:document.querySelector(".native-diagnostics-toolbar select")?.value})');
      return seen.route===route && seen.instance===instance.id;
    }, "restored diagnostics route and selected instance");
  } else {
    const text = mode === "keep" ? "已检测到游戏窗口" : "游戏进程在窗口出现前已退出";
    await until(() => evaluate(`document.querySelector(".runtime-launch-progress")?.textContent.includes(${JSON.stringify(text)})`), text);
    assert.ok(!closed);
    assert.equal((await targets())[0]?.id, original.id);
    if (mode === "early-exit") {
      const terminal = (await invoke("list_instance_sessions", { instanceId: instance.id })).sessions[0];
      assert.equal(terminal.exit_code, 7);
      await until(() => evaluate('document.querySelector(".runtime-launch-progress pre")?.textContent.includes("WINDOW_PROBE_FAILED")'), "early exit log");
      await until(() => evaluate('document.querySelector(".native-runtime")?.textContent.includes("退出码 7") && !document.querySelector(\'[data-action="launch"]\')?.disabled'), "consistent exit and launch controls");
      await screenshot("early-exit.png");
    } else {
      await until(async () => (await invoke("list_instance_sessions", { instanceId: instance.id })).sessions[0]?.exit_code === 0, "normal game exit");
      assert.equal((await targets())[0]?.id, original.id);
    }
    during = await sample();
  }
  if(journey==="workbench-audio")await until(()=>evaluate('document.querySelector("audio")?.paused===false && !localStorage.getItem("ylmcl:music-session")'),"music resumed after game exit");
  const shownRoute=await evaluate("location.hash");
  if (clientJourney && mode === "keep") {
    const attemptId="native-preparation-failure";
    await assert.rejects(invoke("launch_instance",{instanceId:instance.id,attemptId,forceJava:path.join(dir,"absent","java.exe")}));
    const history=await invoke("launch_attempts",{instanceId:instance.id});
    assert.ok(history.some((a)=>a.session_id===game.session_id));
    assert.ok(history.some((a)=>a.id===attemptId && a.error && !a.session_id));
    await evaluate("location.hash = "+JSON.stringify("tools?"+new URLSearchParams({instance:instance.id,attempt:attemptId}))+"; void 0");
    await until(()=>evaluate('document.querySelector(".runtime-record")?.textContent.includes("本次没有游戏日志")'),"retained native pre-process failure");
    await screenshot("this-attempt.png");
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
    restoredRoute: shownRoute,
  };
  await fs.writeFile(
    path.join(dir, "game-window.json"),
    JSON.stringify(report, null, 2),
  );
  console.log(dir, report);
} finally {
  ws?.close();
  if (child.exitCode === null && child.signalCode === null) {
    child.kill();
  }
  await closedHost;
}
}
