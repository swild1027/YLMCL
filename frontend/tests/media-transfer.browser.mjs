// Run against the native-mode frontend or a disposable Tauri CDP fixture.
// Without Tauri the IPC fixtures are only for unrelated startup paths.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { chromium } from "playwright";
import { casePage, recordFailure } from "./caseTrace.mjs";

const cdp = process.env.YLMCL_QA_WEBVIEW_CDP;
const browser = cdp
  ? await chromium.connectOverCDP(cdp)
  : await chromium.launch({
      headless: true,
      executablePath: process.env.BROWSER_EXECUTABLE,
    });
let page;
try {
  page = cdp
    ? browser
        .contexts()
        .flatMap((context) => context.pages())
        .find((candidate) =>
          /^(https?:\/\/tauri\.localhost\/|tauri:\/\/localhost\/)/.test(
            candidate.url(),
          ),
        )
    : await casePage(browser);
  if (!page) throw Error("The isolated Tauri WebView is not ready.");
  if (!cdp)
    await page.addInitScript(() => {
      window.__TAURI_INTERNALS__ = {
        transformCallback: () => 1,
        invoke: async (command) => {
          switch (command) {
            case "list_instances":
              return { instances: [], issues: [] };
            case "launcher_state":
              return { settings: {} };
            case "active_downloads":
              return { tasks: [] };
            case "workspace_paths":
              return { version: "fixture", exists: [] };
            case "suite_info":
              return { installed: false };
            default:
              throw Error("Unexpected command " + command);
          }
        },
      };
    });
  const img = await readFile(
    new URL("../src/assets/covers/Grass.png", import.meta.url),
  );
  const audio = Buffer.from(
    "524946463400000057415645666d74201000000001000100401f0000803e0000020010006461746110000000" +
      "00".repeat(16),
    "hex",
  );
  const source = new URL(cdp ? page.url() : process.env.FRONTEND_URL);
  source.hash = "settings?section=maintenance";
  await page.goto(source.href);
  const picture = {
    id: "a0000000-0000-4000-8000-000000000001",
    name: "旧首页.png",
  };
  const track = {
    id: "a0000000-0000-4000-8000-000000000002",
    name: "静音.wav",
  };
  await page.evaluate(
    async ({ picture, track, image, wave }) => {
      localStorage.setItem(
        "ylmcl:workbench:v2",
        JSON.stringify({
          pictures: [picture, { id: "external-missing", name: "旧丢失.png" }],
          tracks: [track],
          picture: picture.id,
          x: 31,
          y: 62,
          dim: 20,
          blur: 3,
          fit: "contain",
          rotate: true,
          volume: 0,
          autoplay: true,
          shuffle: true,
          pauseInGame: true,
          title: "不应进入媒体包",
          feed: "https://example.invalid/private",
        }),
      );
      await new Promise((resolve, reject) => {
        const open = indexedDB.open("ylmcl-workbench-media", 1);
        open.onupgradeneeded = () => open.result.createObjectStore("files");
        open.onerror = () => reject(open.error);
        open.onsuccess = () => {
          const db = open.result;
          const tx = db.transaction("files", "readwrite");
          const store = tx.objectStore("files");
          store.put(new Blob([Uint8Array.from(image)]), picture.id);
          store.put(new Blob([Uint8Array.from(wave)]), track.id);
          tx.oncomplete = () => {
            db.close();
            resolve();
          };
          tx.onabort = () => reject(tx.error);
        };
      });
    },
    { picture, track, image: [...img], wave: [...audio] },
  );
  await page.reload();
  await page.locator("summary").filter({ hasText: "迁入新版的媒体" }).click();
  const downloading = page.waitForEvent("download");
  await page.getByRole("button", { name: "导出媒体迁移包" }).click();
  const download = await downloading;
  assert.match(download.suggestedFilename(), /\.ylmcl-media$/);
  const file = await readFile(await download.path());
  assert.equal(file.subarray(0, 12).toString(), "YLMCLMEDIA1\n");
  const content = 16 + file.readUInt32LE(12);
  const manifest = JSON.parse(file.subarray(16, content).toString());
  assert.deepEqual(Object.keys(manifest).sort(), [
    "music",
    "pictures",
    "scene",
    "tracks",
  ]);
  assert.equal(manifest.pictures[0].bytes, img.length);
  assert.equal(manifest.pictures[1].bytes, 0);
  assert.equal(manifest.scene.active, picture.id.replaceAll("-", ""));
  assert.equal(manifest.scene.framing.x, 31);
  assert.equal(manifest.scene.framing.fit, "contain");
  assert.equal(manifest.music.autoplay, true);
  assert.deepEqual(file.subarray(content), Buffer.concat([img, audio]));
  assert.equal(
    await page.evaluate(
      () =>
        JSON.parse(localStorage.getItem("ylmcl:workbench:v2")).pictures.length,
    ),
    2,
  );
  if (process.env.YLMCL_QA_MEDIA_PACKAGE)
    await download.saveAs(process.env.YLMCL_QA_MEDIA_PACKAGE);
  source.hash = "settings?section=appearance";
  await page.goto(source.href);
  await page.getByRole("button", { name: "使用蓝夜营地" }).click();
  const preview = page.locator(".personalization .scene-preview").first();
  const art = preview.locator(".scene-picture");
  const initial = await art.evaluate(async (img) => {
    await img.decode();
    return { src: img.currentSrc, fit: img.style.objectFit, position: img.style.objectPosition };
  });
  assert.match(initial.src, /blue-camp/);
  assert.deepEqual([initial.fit, initial.position], ["cover", "60% 58%"]);
  await page.getByRole("button", { name: "调整取景", exact: true }).click();
  const editor = page.getByRole("dialog").filter({ hasText: "首页取景" });
  await editor.getByLabel("适配方式").selectOption("contain");
  await editor.getByRole("button", { name: "应用到首页" }).click();
  await editor.waitFor({ state: "hidden" });
  assert.equal(await art.evaluate((img) => img.style.objectFit), "contain");
  if (process.env.YLMCL_QA_CAMP_PREVIEW)
    await preview.screenshot({ path: process.env.YLMCL_QA_CAMP_PREVIEW });
  source.hash = "settings?section=maintenance";
  await page.goto(source.href);
  await page.locator("summary").filter({ hasText: "迁入新版的媒体" }).click();
  const campDownloading = page.waitForEvent("download");
  await page.getByRole("button", { name: "导出媒体迁移包" }).click();
  const campDownload = await campDownloading;
  const withPreset = await readFile(await campDownload.path());
  const offset = 16 + withPreset.readUInt32LE(12);
  const camp = JSON.parse(withPreset.subarray(16, offset).toString());
  assert.deepEqual(camp.scene, {
    active: "blue-camp",
    unavailablePreset: false,
    rotate: false,
    framing: { fit: "contain", x: 60, y: 58, dim: 8, blur: 0 },
  });
  assert.deepEqual(camp.pictures, manifest.pictures);
  assert.deepEqual(withPreset.subarray(offset), Buffer.concat([img, audio]));
  if (process.env.YLMCL_QA_CAMP_PACKAGE)
    await campDownload.saveAs(process.env.YLMCL_QA_CAMP_PACKAGE);
  console.log(
    "Media export verified for a library selection and the built-in Blue Camp, including edited framing and unchanged media bytes.",
  );
} catch (error) {
  if (page) await recordFailure(browser);
  throw error;
} finally {
  await browser.close();
}
