import assert from "node:assert/strict";
import { spawn, execFile } from "node:child_process";
import { createRequire } from "node:module";
import fs from "node:fs/promises";
import net from "node:net";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { setTimeout as sleep } from "node:timers/promises";

const [exe, scratch, suite] = process.argv.slice(2);
if (!exe || !scratch || ![exe, scratch].every((v) => path.isAbsolute(v)))
  throw Error("Expected absolute candidate executable and scratch paths");
const { chromium } = createRequire(new URL("../frontend/package.json", import.meta.url))(
  process.env.PLAYWRIGHT_MODULE || "playwright",
);
const root = fileURLToPath(new URL("../", import.meta.url));
const demo = await fs.mkdtemp(path.join(scratch, "player-space-")),
  data = path.join(demo, "data"),
  profile = path.join(demo, "webview");
await fs.mkdir(data);
await fs.writeFile(
  path.join(data, "version-scan.json"),
  JSON.stringify({ schema_version: 1, automatic_started_unix_ms: 1 }),
);
let id, retained;
const b = (p, n) => p.getByRole("button", { name: n, exact: true });
const fold = (p, n) => p.locator("summary").filter({ hasText: n }).click();
const route = (p, h) =>
  p.evaluate((v) => {
    location.hash = v;
  }, h);
const evidence = {};
for (let round = 0; round < 2; round++) {
  const server = net.createServer();
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  const port = server.address().port;
  await new Promise((r) => server.close(r));
  const child = spawn(
    exe,
    ["--data-dir=" + data, "--webview-data-dir=" + profile],
    {
      windowsHide: true,
      stdio: "ignore",
      env: {
        ...process.env,
        WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:
          "--remote-debugging-port=" + port,
      },
    },
  );
  let browser;
  try {
    for (let n = 0; n < 140; n++) {
      if (child.exitCode !== null) throw Error("Desktop exited before WebView");
      try {
        if ((await fetch("http://127.0.0.1:" + port + "/json/list")).ok) break;
      } catch {}
      await sleep(250);
    }
    browser = await chromium.connectOverCDP("http://127.0.0.1:" + port);
    const page = browser.contexts()[0].pages()[0];
    page.setDefaultTimeout(15000);
    await page.waitForFunction(
      () =>
        location.hostname === "tauri.localhost" &&
        !!window.__TAURI_INTERNALS__?.invoke,
    );
    const invoke = (c, a = {}) =>
      page.evaluate(
        ([cmd, args]) => window.__TAURI_INTERNALS__.invoke(cmd, args),
        [c, a],
      );
    const shot = async (n) => {
      await page.waitForTimeout(250);
      await page.screenshot({ path: path.join(scratch, n + ".png") });
    };
    if (!round) {
      id = (
        await invoke("create_instance", {
          request: { name: "林间小屋", version: "1.20.1" },
        })
      ).id;
      await invoke("create_instance", {
        request: { name: "原版存档", version: "1.21.1" },
      });
      await invoke("select_instance", { request: { instance_id: id } });
      const svg = await fs.readFile(
        path.join(root, "frontend/src/assets/blue-camp.svg"),
        "utf8",
      );
      const png = await page.evaluate(async (s) => {
        const im = new Image();
        im.src =
          "data:image/svg+xml;base64," +
          btoa(String.fromCharCode(...new TextEncoder().encode(s)));
        await im.decode();
        const c = document.createElement("canvas");
        c.width = 960;
        c.height = 320;
        c.getContext("2d").drawImage(im, 0, 0, 960, 320);
        return c.toDataURL("image/png").split(",")[1];
      }, svg);
      const photo = path.join(demo, "蓝夜营地.png");
      await fs.writeFile(photo, Buffer.from(png, "base64"));
      retained = await invoke("player_tool", {
        request: {
          op: "pin_moment",
          instance_id: id,
          id: "camp-night",
          note: "屋顶完工，营地第一次亮起了灯。",
          screenshot: photo,
        },
      });
      await page.reload();
      await route(page, "instances?version=" + id + "&tab=overview");
      await page.getByRole("button", { name: /游戏时刻/ }).click();
      await b(page, "用作首页背景").click();
      const framing = page.getByRole("dialog", { name: "首页取景" });
      await framing.waitFor();
      await framing.getByRole("slider", { name: /水平取景/ }).fill("64");
      await framing.getByRole("slider", { name: /压暗/ }).fill("8");
      await framing.locator(".scene-picture").evaluate((im) => im.decode());
      await shot("01-framing");
      await framing.getByRole("button", { name: "应用到首页" }).click();
      await framing.waitFor({ state: "hidden" });
      await page.keyboard.press("Escape");
      await route(page, "home");
      await page.waitForFunction(() =>
        document
          .querySelector(".launch-scene .scene-picture")
          ?.src.startsWith("blob:"),
      );
      await shot("02-home");
      await route(page, "settings?section=appearance");
      await page.locator(".personalization .scene-picture").waitFor();
      await page.waitForFunction(() =>
        document
          .querySelector(".personalization .scene-picture")
          ?.src.startsWith("blob:"),
      );
      await shot("03-studio");
      await fold(page, "标题栏与导航");
      await page.getByLabel("标题栏文字").fill("林间工作台");
      await page
        .getByRole("checkbox", { name: "Java 环境", exact: true })
        .uncheck();
      await page.keyboard.press("F12");
      await page
        .getByRole("link", { name: "Java 环境", exact: true })
        .waitFor();
      await page.keyboard.press("F12");
      await page
        .getByRole("checkbox", { name: "Java 环境", exact: true })
        .check();
      await fold(page, "背景音乐");
      const rate = 22050,
        count = rate * 8,
        wav = Buffer.alloc(44 + count * 2);
      wav.write("RIFF");
      wav.writeUInt32LE(wav.length - 8, 4);
      wav.write("WAVEfmt ", 8);
      wav.writeUInt32LE(16, 16);
      wav.writeUInt16LE(1, 20);
      wav.writeUInt16LE(1, 22);
      wav.writeUInt32LE(rate, 24);
      wav.writeUInt32LE(rate * 2, 28);
      wav.writeUInt16LE(2, 32);
      wav.writeUInt16LE(16, 34);
      wav.write("data", 36);
      wav.writeUInt32LE(count * 2, 40);
      const notes = [196, 246.94, 293.66, 369.99, 329.63, 246.94];
      for (let i = 0; i < count; i++) {
        const t = i / rate;
        let v = 0;
        notes.forEach((hz, n) => {
          const x = t - n * 0.78;
          if (x >= 0)
            v +=
              (Math.sin(2 * Math.PI * hz * x) +
                0.16 * Math.sin(4 * Math.PI * hz * x)) *
              Math.min(1, x / 0.025) *
              Math.exp(-1.6 * x);
        });
        wav.writeInt16LE(
          Math.round(2450 * v * Math.min(1, (8 - t) / 0.5)),
          44 + i * 2,
        );
      }
      await page
        .locator('input[accept="audio/*"]')
        .setInputFiles({
          name: "营火 · 六音.wav",
          mimeType: "audio/wav",
          buffer: wav,
        });
      await b(page, "播放").click();
      await page.waitForFunction(() => {
        const a = document.querySelector("audio");
        return a && !a.paused && a.readyState >= 2;
      });
      await b(page, "暂停").click();
      evidence.audio = true;
      await route(page, "settings?section=sources");
      await page.getByLabel("新下载文件命名").selectOption("prefix");
      await page.getByText("[钠] sodium-0.5.11.jar", { exact: true }).waitFor();
      await shot("04-resources");
      await route(page, "settings?section=maintenance");
      await fold(page, "迁移设置");
      const dump = path.join(demo, "测试偏好.json");
      // Drive only the candidate's own native Save dialog. Never type into whichever window has focus.
      const saveDialog = promisify(execFile)(
        "pwsh",
        [
          "-NoProfile",
          "-Command",
          `
       Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
       $end=(Get-Date).AddSeconds(25)
       $target=$null
       while(!$target -and (Get-Date) -lt $end){
         $windows=[Windows.Automation.AutomationElement]::RootElement.FindAll([Windows.Automation.TreeScope]::Children,[Windows.Automation.Condition]::TrueCondition)
         foreach($w in $windows){if($w.Current.ProcessId -eq [int]$env:UI_PROBE_PID -and $w.Current.Name -eq '导出启动器偏好'){$target=$w;break}}
         if(!$target){Start-Sleep -Milliseconds 150}
       }
       if(!$target){throw 'Native save dialog not observed'}
       Add-Type -TypeDefinition @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class SaveProbe {
 public delegate bool Visit(IntPtr w, IntPtr p);
 [DllImport("user32.dll")] public static extern bool EnumChildWindows(IntPtr w, Visit cb,IntPtr p);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr w,StringBuilder s,int n);
 [DllImport("user32.dll",CharSet=CharSet.Unicode,EntryPoint="SendMessageW")] static extern IntPtr Read(IntPtr w,uint m,IntPtr a,StringBuilder b);
 [DllImport("user32.dll",CharSet=CharSet.Unicode,EntryPoint="SendMessageW")] static extern IntPtr Write(IntPtr w,uint m,IntPtr a,string b);
 [DllImport("user32.dll")] static extern bool PostMessage(IntPtr w,uint m,IntPtr a,IntPtr b);
 public static bool Save(IntPtr dialog,string file) {
  var found=IntPtr.Zero;
  EnumChildWindows(dialog,(w,p)=>{var c=new StringBuilder(128);GetClassName(w,c,128);if(c.ToString()=="Edit"){var name=new StringBuilder(512);Read(w,13,(IntPtr)512,name);if(name.ToString().StartsWith("ylmcl-preferences",StringComparison.OrdinalIgnoreCase)){found=w;return false;}}return true;},IntPtr.Zero);
  if(found==IntPtr.Zero)return false;
  Write(found,12,IntPtr.Zero,file);
  return PostMessage(dialog,273,(IntPtr)1,IntPtr.Zero);
 }
}
"@
       $done=$false;while(!$done -and (Get-Date) -lt $end){$done=[SaveProbe]::Save([IntPtr]$target.Current.NativeWindowHandle,$env:UI_PROBE_FILE);if(!$done){Start-Sleep -Milliseconds 170}}
       if(!$done){throw 'Expected named edit not found in controlled Save dialog'}
     `,
        ],
        {
          windowsHide: true,
          env: {
            ...process.env,
            UI_PROBE_PID: String(child.pid),
            UI_PROBE_FILE: dump,
          },
        },
      );
      saveDialog.catch(() => {});
      await b(page, "导出设置").click();
      await saveDialog;
      await page.getByText("已导出设置。", { exact: true }).waitFor();
      const backup = JSON.parse(await fs.readFile(dump, "utf8"));
      assert.equal(backup.format, "ylmcl-preferences/1");
      assert.ok(!("pre_launch_command" in backup.game));
      assert.ok(!JSON.stringify(backup).includes("access_token"));
      const original = await invoke("portable_settings");
      backup.game.transfers.download.target_dir = path.join(
        demo,
        "不在本机的目录",
      );
      backup.workspace.title = "林间工作台";
      backup.game.memory = { fixed: { megabytes: 4096 } };
      await page
        .locator(".bench-maintenance input[type=file]")
        .setInputFiles({
          name: "偏好.json",
          mimeType: "application/json",
          buffer: Buffer.from(JSON.stringify(backup)),
        });
      const migration = page.getByRole("dialog", { name: "预览设置迁移" });
      await migration.getByText(/保留本机安装位置/).waitFor();
      await shot("05-migration");
      await migration.getByRole("button", { name: "应用这份偏好" }).click();
      await migration.waitFor({ state: "hidden" });
      const applied = await invoke("portable_settings");
      assert.equal(
        applied.transfers.download.target_dir,
        original.transfers.download.target_dir,
      );
      assert.equal(applied.memory.fixed.megabytes, 4096);
      evidence.transfer = true;
      assert.equal(
        await invoke("resource_install_name", {
          original: "example.jar",
          label: { title: "山/月", suffix: false },
          dataPack: false,
        }),
        "[山·月] example.jar",
      );
      assert.ok((await fs.stat(path.join(data, "logs/launcher.log"))).size > 0);
      await route(page, "settings?section=maintenance");
      const releases = page.getByRole("checkbox", { name: "Minecraft 正式版" });
      await releases.check();
      await b(page, "检查已选订阅").click();
      await page.waitForFunction(
        () =>
          !document.querySelector(".bench-maintenance button:disabled") ||
          !!document.querySelector(".news-line") ||
          !!document.querySelector(".bench-feedback"),
        {},
        { timeout: 45000 },
      );
      await b(page, "检查已选订阅").waitFor();
      await page.waitForFunction(
        () =>
          !Array.from(document.querySelectorAll("button")).find(
            (b) => b.textContent === "检查已选订阅",
          )?.disabled,
        {},
        { timeout: 45000 },
      );
      evidence.minecraftCheck = await page
        .locator(".news-line, .bench-feedback")
        .allTextContents();
      await releases.uncheck();
      if (suite) {
        await invoke("suite_install_local", { path: suite });
        assert.ok((await invoke("suite_info")).installed);
      }
    } else {
      await route(page, "home");
      await page.waitForFunction(() =>
        document
          .querySelector(".launch-scene .scene-picture")
          ?.src.startsWith("blob:"),
      );
      await page.getByText("林间小屋", { exact: true }).first().waitFor();
      assert.equal(
        await page
          .locator(".launch-scene .scene-picture")
          .evaluate((el) => el.style.objectPosition),
        "64% 60%",
      );
      assert.equal(
        (await invoke("portable_settings")).memory.fixed.megabytes,
        4096,
      );
      evidence.reopened = true;
      if (suite) {
        await route(page, "server-console");
        const frame = page.frameLocator("iframe");
        await frame.locator("h1").first().waitFor({ timeout: 20000 });
        await shot("06-server");
        await route(page, "home");
        evidence.suite = true;
      }
      const rid = (
        await promisify(execFile)(
          "pwsh",
          [
            "-NoProfile",
            "-Command",
            "Add-Type -Path 'scripts/windows-integrity.cs'; [Ylmcl.DevTools.WindowsIntegrity]::ProcessRid((Get-Process -Id " +
              child.pid +
              ").Handle)",
          ],
          { windowsHide: true },
        )
      ).stdout.trim();
      assert.equal(Number(rid), 8192);
      await fs.writeFile(
        path.join(scratch, "preview.json"),
        JSON.stringify({ exe, data, profile, id, rid, evidence }, null, 2),
      );
    }
  } finally {
    if (browser) await browser.close();
    child.kill();
    await sleep(850);
  }
}
console.log("Native workbench round trip passed:", demo, evidence);
