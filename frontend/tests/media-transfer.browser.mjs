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
  console.log(
    "IndexedDB → export button → downloaded migration bundle verified.",
  );
} catch (error) {
  if (page) await recordFailure(page, error);
  throw error;
} finally {
  await browser.close();
}
