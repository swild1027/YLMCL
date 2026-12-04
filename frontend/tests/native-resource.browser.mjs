import {casePage,recordFailure} from "./caseTrace.mjs";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { resolve } from "node:path";

const { chromium } = createRequire(import.meta.url)(
  process.env.PLAYWRIGHT_MODULE || "playwright",
);
const url = process.env.FRONTEND_URL || "http://127.0.0.1:1420";
const browser = await chromium.launch({
  headless: true,
  executablePath: process.env.BROWSER_EXECUTABLE,
});

async function setup(page, category, options = {}) {
  page.setDefaultTimeout(10000);
  await page.addInitScript(
    ({ category, options }) => {
      if (options.savedSource) localStorage.setItem("ylmcl:workbench:v2", JSON.stringify({catalog:options.savedSource, naming:options.naming ?? "original"}));
      const instance = {
        schema_version: 1,
        id: "instance-a",
        name: "林间小屋",
        game_dir: "test-game",
        source: { kind: "official", id: "official" },
        components: [
          { id: "game", version: "1.20.1" },
          { id: "fabric", version: "0.15" },
        ],
        identity: { name: "Miner", uuid: "fixture" },
        install_revision: 1,
        installed: true,
        selected: true,
        created_unix_ms: 0,
        updated_unix_ms: 0,
      };
      const project = {
        source_id: "modrinth-v2",
        project_id: "project",
        title: "Sodium",
        categories: ["optimization"],
        localized_title: "钠",
        summary: "A rendering engine for Minecraft.",
        downloads: 125000,
        updated_at: "2026-10-27T00:00:00Z",
        game_versions: ["1.21.1", "1.20.1", ...(options.longVersions ? Array.from({length:18},(_,i) => "1.16." + i) : [])],
        project_url: "https://modrinth.com/mod/sodium",
        mcmod_url: "https://www.mcmod.cn/class/2785.html",
        icon_url: "https://cdn.modrinth.com/data/AANobbMI/test-cover.png",
      };
      const curseForge = {
        ...project,
        source_id: "curseforge-v1",
        project_url: "https://www.curseforge.com/minecraft/mc-mods/sodium",
      };
      const ext = { mod: ".jar", modpack: ".mrpack" }[category] || ".zip";
      const checksum = { algorithm: "sha1", value: "0".repeat(40) };
      const releases = [
        ["alpha", "下一版试验", "alpha", "2026-10-28", "fabric"],
        [
          "file",
          "稳定发行版",
          "release",
          "2026-10-26",
          category === "modpack" ? "forge" : "fabric",
        ],
        ["beta", "测试发行版", "beta", "2026-10-24", "forge"],
        ["old", "早期发行版", "alpha", "2026-10-22", "fabric"],
      ].map(([id, name, channel, date, loader]) => ({
        source_id: project.source_id,
        project_id: project.project_id,
        version_id: id,
        file_id: id,
        file_name: id + ext,
        version_name: name,
        version_number: id,
        release_channel: channel,
        published_at: date + "T00:00:00Z",
        game_versions: ["1.20.1"],
        loaders: [category === "datapack" ? "datapack" : loader],
        checksum,
        availability: "compatibility_unknown",
        downloads: 1024,
        dependencies: [
          { project_id: "needed", kind: "required" },
          { project_id: "exclusive", kind: "incompatible" },
        ],
      }));
      window.calls = [];
      const tasks = new Map();
      const savedProjects = new Map();
      let latest = null;
      let revision = 0;
      const visibleTask = (kind, result, error = null) => {
        const task = {
          task_id: kind + "-task",
          execution_id: kind + "-attempt-1",
          created_unix_ms: 1,
          updated_unix_ms: 1,
          instance_id: kind === "pack" ? "prepared-pack-instance" : instance.id,
          attempt: 1, kind, title: kind === "pack" ? "我的测试版本" : "资源安装",
          state: error ? "failed" : "succeeded", phase: "preparing",
          stages: [], execution: { activity: null, progress: null, failed_files: [], failed_files_dropped: 0 },
          network_bytes: 10, can_pause: false, can_resume: false, can_cancel: false,
          can_retry: !!error, error, result, control_reason: null,
          previous_attempts: [],
        };
        tasks.set(task.task_id, task);
        latest = task;
        revision += 1;
        return task;
      };
      let receipts = [];
      window.__TAURI_INTERNALS__ = {
        metadata: {
          currentWindow: { label: "main" },
          currentWebview: { label: "main" },
        },
        transformCallback: () => 1,
        convertFileSrc: (path) => path,
        invoke: async (cmd, args) => {
          window.calls.push({ cmd, args });
          const request = args?.request;
          const selected =
            request?.source === "curseforge-v1" ? curseForge : project;
          if (
            [
              "plugin:event|listen",
              "plugin:event|unlisten",
              "plugin:opener|open_url",
            ].includes(cmd)
          )
            return 1;
          if (cmd === "list_instance_sessions") return { sessions: [] };
          if (cmd === "list_instances")
            return options.empty
              ? { instances: [] }
              : { instances: [instance], selected_instance_id: instance.id };
          if (cmd === "list_accounts") return { accounts: [] };
          if (cmd === "get_appearance")
            return {
              target: args.target,
              display_name: "Steve",
              model: "classic",
              source: "default",
            };
          if (cmd === "launcher_state")
            return { isolation_policy: "off", settings: {} };
          if (cmd === "set_resource_bookmark" || cmd === "resource_bookmarks") {
            const scope = JSON.stringify([args.instanceId || null,args.category]);
            const items = savedProjects.get(scope) || new Map();
            if (cmd === "resource_bookmarks") return Array.from(items.values());
            const id = args.project.source_id+":"+args.project.project_id;
            if (args.saved) items.set(id,args.project); else items.delete(id);
            savedProjects.set(scope,items); return;
          }
          if (cmd === "search_resources") {
            if (options.failCurse && request.source === "curseforge-v1" && !window.curseRecovered) {
              throw Error("模拟来源不可用");
            }
            if (options.sample) return options.sample.search;
            if (options.mixedSlow) {
              const { offset, limit } = request.page;
              if (offset === 0 && request.source === "curseforge-v1") await new Promise(r=>setTimeout(r,85));
              if (offset === 10 && request.source === "curseforge-v1")
                await new Promise((resolve) => { window.releaseSlowPage = resolve; });
              return { category, page: { offset, limit, has_more: offset + limit < 50 },
                items: Array.from({ length: limit }, (_, i) => ({ ...selected,
                  project_id: String(offset + i), title: request.source + "-" + (offset + i), localized_title: undefined })) };
            }
            if (options.longCatalog && !request.search && request.source === "modrinth-v2") {
              const { offset, limit } = request.page;
              if (offset === 20 && options.retry && !window.failedPage) {
                window.failedPage = true;
                throw Error("模拟网络中断");
              }
              if (offset === 40 && options.holdLast)
                await new Promise((resolve) => { window.finishOldSearch = resolve; });
              const items = Array.from({ length: limit }, (_, index) => ({
                ...selected,
                project_id: String(offset + index), title: "项目 " + (offset + index),
                localized_title: undefined, icon_url: undefined,
              }));
              return { category: request.category, page: { offset, limit, has_more: offset < 40 }, items };
            }
            return {
              category: request.category,
              page: {
                ...request.page,
                has_more: !request.search && request.source === "modrinth-v2" && request.page.offset === 0,
              },
              items: request.page.offset
                ? [
                    {
                      ...selected,
                      project_id: "second",
                      title: "Other project",
                      localized_title: undefined,
                    },
                  ]
                : [selected],
            };
          }
          if (cmd === "list_resource_files") {
            if (options.sample)
              return {
                ...options.sample.files,
                loader: request.loader,
                game_version: request.game_version,
                project_id: request.project_id,
              };
            const sourceFiles = releases.map((release) => ({
              ...release,
              source_id: selected.source_id,
              ...(options.curseforgeRestricted &&
              selected === curseForge &&
              release.file_id === "file"
                ? { availability: "source_restricted", checksum: undefined }
                : {}),
            }));
            const filtered = request.loader
              ? sourceFiles.filter((release) =>
                  release.loaders.includes(request.loader),
                )
              : sourceFiles;
            const lastPage = !request.loader && request.page.offset > 0;
            return {
              source_id: selected.source_id,
              project_id: request.project_id,
              game_version: request.game_version,
              loader: request.loader,
              available_loaders:
                category === "datapack" ? ["datapack"] : ["fabric", "forge"],
              page: { ...request.page, has_more: !request.loader && !lastPage },
              files: request.loader
                ? filtered
                : lastPage
                  ? filtered.slice(3)
                  : filtered.slice(0, 3),
            };
          }
          if (cmd === "check_resource_file") return window.probeMissing ? "missing" : "verified";
          if (cmd === "list_installed_resources") {
            if (args.instanceId !== instance.id) throw Error("wrong instance");
            return { instance_id: instance.id, receipts };
          }
          if (cmd === "list_resource_worlds") return ["新世界", "TestWorld"];
          if (cmd === "list_java") return { runtimes: [], failures: 0 };
          if (cmd === "active_downloads")
            return { tasks: [], revision, latest_finished: latest, java_revision: 0 };
          if (cmd === "download_history")
            return { tasks: Array.from(tasks.values()), next_offset: null, issues: [] };
          if (cmd === "wait_download" || cmd === "status_download")
            return tasks.get(args.id);
          if (cmd === "download_origin_activity") return [];
          if (cmd === "start_download" && args.recipe.kind === "resource") {
            const request = args.recipe.request;
            const file_name = request.file_id + ext;
            const receipt = {
              receipt_id: "receipt",
              instance_id: instance.id,
              source_id: selected.source_id,
              project_id: project.project_id,
              version_id: "file",
              file_id: "file",
              file_name,
              relative_path: "content/" + file_name,
              sha1: checksum.value,
              size_bytes: 10,
              game_version: request.game_version,
              enabled: true,
              installed_unix_ms: 0,
            };
            receipts = [receipt];
            return visibleTask("resource", { instance_id: instance.id, receipt, reused: false });
          }
          if (cmd === "set_resource_enabled") {
            receipts[0].enabled = request.enabled;
            return receipts[0];
          }
          if (cmd === "remove_resource_file") {
            receipts = [];
            return { instance_id: instance.id, receipts };
          }
          if (cmd === "start_download" && args.recipe.kind === "online_pack") {
            return visibleTask("pack", null, { code: "install_failed", message: "受控安装失败，保留已创建实例" });
          }
          if (cmd === "retry_download") {
            const before = tasks.get(args.id);
            const task = { ...before, execution_id: "pack-attempt-2", attempt: 2,
              can_retry: false, error: null, state: "succeeded", result: { task_id: args.id } };
            tasks.set(args.id, task);
            latest = task;
            revision += 1;
            return task;
          }
          if (cmd === "subscribe_job" || cmd === "unsubscribe_job") return;
          throw Error("unexpected " + cmd);
        },
      };
    },
    { category, options },
  );
  await page.goto(
    url +
      "/#download?category=" +
      category +
      (options.context ? "&instance=instance-a" : ""),
  );
}

const calls = (page, command) =>
  page.evaluate(
    (cmd) =>
      window.calls.filter((call) => call.cmd === cmd).map((call) => call.args),
    command,
  );
const project = (page) => page.getByRole("button", { name: /钠 Sodium/ });
const version = (page) => page.getByLabel("游戏版本", { exact: true });
const back = (page) => page.getByRole("button", { name: "返回资源列表" });

try {
  {
    const page = await casePage(browser, {viewport:{width:900,height:700}});
    await setup(page,"mod",{savedSource:"modrinth-v2",longVersions:true});
    await project(page).first().click();
    const trigger = page.getByRole("button",{name:/^游戏版本：/});
    await trigger.click();
    const search = page.getByRole("searchbox",{name:"查找版本号"});
    await search.fill("1.16.15");
    await search.press("Escape");
    await page.getByRole("dialog",{name:"游戏版本"}).waitFor({state:"hidden"});
    await page.waitForFunction(() => document.activeElement?.classList.contains("version-trigger"));
    await trigger.click();
    await search.fill("1.20.1");
    await search.press("ArrowDown");
    await page.keyboard.press("Enter");
    await page.getByRole("button",{name:"游戏版本：1.20.1"}).waitFor();
    await page.close();
  }
  if (process.argv.includes("--versions-only")) {
    for (const category of [
      "mod",
      "modpack",
      "shader",
      "resourcepack",
      "datapack",
    ]) {
      const page = await casePage(browser, {
        viewport: { width: 1280, height: 800 },
      });
      await setup(page, category, { savedSource:"modrinth-v2", context: category === "mod" });
      await project(page).click();
      await version(page).selectOption("1.20.1");
      const list = page.getByRole("list", { name: "发行版（最新优先）" });
      await list.getByRole("button", { name: /稳定发行版/ }).waitFor();
      const rows = list.locator(".release-row");
      for (let i = 0; i < (await rows.count()); i++) {
        assert.match(
          await rows.nth(i).locator("time").innerText(),
          /^发布于 2026/,
        );
        assert.match(
          await rows.nth(i).locator(".release-channel").innerText(),
          /正式版|测试版/,
        );
      }
      await list.getByRole("button", { name: /稳定发行版/ }).click();
      const dialog = page.getByRole("dialog");
      await dialog.waitFor();
      await dialog.getByText("正式版", { exact: true }).waitFor();
      await dialog.locator("time").filter({ hasText: "2026/10/26" }).waitFor();
      assert.equal(
        await dialog.getByRole("region", { name: "基础组件选择" }).count(),
        0,
      );
      if (process.env.SCREENSHOT_DIR && category === "modpack")
        await page.screenshot({
          path: process.env.SCREENSHOT_DIR + "/pack-confirm.png",
        });
      await page.close();
    }
    console.log(
      "PASS: dates/types across all five categories and confirmations; no pack component selector",
    );
  } else {
    {
      const page = await casePage(browser);
      await setup(page, "mod", { failCurse: true });
      await page.getByLabel("来源", { exact: true }).selectOption("all");
      await page.getByRole("alert").filter({ hasText: "CurseForge" }).waitFor();
      await page.locator(".catalog-row").filter({ hasText: "Other project" }).waitFor();
      const requests = await calls(page, "search_resources");
      await page.evaluate(() => { window.curseRecovered = true; });
      await page.getByRole("button", { name: "重试", exact: true }).click();
      await page.locator(".catalog-row").filter({ hasText: "CurseForge" }).first().waitFor();
      assert.deepEqual((await calls(page, "search_resources")).slice(requests.length)
        .map(({request}) => [request.source, request.page.offset]), [["curseforge-v1", 0]]);
      await page.close();
    }
    {
      const page = await casePage(browser);
      await setup(page, "mod");
      await page.getByLabel("来源", { exact: true }).selectOption("all");
      const rows = page.locator(".catalog-row").filter({ hasText: "Sodium" });
      await rows.nth(1).waitFor();
      assert.match(await rows.nth(0).innerText(), /Modrinth/);
      assert.match(await rows.nth(1).innerText(), /CurseForge/);
      await rows.nth(1).getByText("性能优化", { exact: true }).waitFor();
      await rows.nth(1).click();
      await page.getByRole("link", { name: "查看 CurseForge" }).waitFor();
      await page.waitForFunction(() => window.calls.some(call =>
        call.cmd === "list_resource_files" && call.args.request.source === "curseforge-v1"));
      await page.close();
    }
    for (const [width, height, holdLast] of [[1280, 820, true], [900, 620, false], [390, 740, false]]) {
      const page = await casePage(browser, { viewport: { width, height } });
      await setup(page, "mod", { savedSource:"modrinth-v2", longCatalog: true, retry: true, holdLast });
      const rows = page.locator(".catalog-row");
      await rows.nth(19).waitFor();
      const pane = page.locator(".center-pane");
      const readShell = () => page.evaluate(() => ({
        documentHeight: document.scrollingElement.scrollHeight,
        y: window.scrollY,
        bar: document.querySelector(".titlebar").getBoundingClientRect().top,
        sidebar: document.querySelector(".sidebar").getBoundingClientRect().top,
        categories: document.querySelector(".center-nav").getBoundingClientRect().top,
      }));
      const start = await readShell();
      assert.equal(start.documentHeight, height);
      const wheel = async (delta) => {
        const bounds = await pane.boundingBox();
        await page.mouse.move(bounds.x + bounds.width / 2, bounds.y + bounds.height * 0.8);
        await page.mouse.wheel(0, delta);
      };
      const offsets = async () => (await calls(page, "search_resources"))
        .map(({ request }) => request.page.offset).filter((offset) => offset > 0);
      const extent = await pane.evaluate((el) => el.scrollHeight - el.clientHeight);
      await wheel(extent - 380);
      await page.getByRole("alert").filter({ hasText: "下一页加载失败" }).waitFor();
      assert.ok(await pane.evaluate((el) => el.scrollTop + el.clientHeight < el.scrollHeight));
      assert.equal(await rows.count(), 20);
      await wheel(3000);
      await page.getByRole("button", { name: "重试", exact: true }).click();
      await rows.nth(39).waitFor();
      assert.deepEqual(await offsets(), [20, 20]);
      const current = rows.nth(30);
      await current.scrollIntoViewIfNeeded();
      const top = await pane.evaluate((el) => el.scrollTop);
      await current.click();
      await back(page).click();
      assert.equal(await pane.evaluate((el) => el.scrollTop), top);
      assert.equal(await current.evaluate((el) => el === document.activeElement), true);
      await wheel(5000);
      if (holdLast) {
        await page.waitForFunction(() => !!window.finishOldSearch);
        await page.getByLabel("来源", { exact: true }).selectOption("curseforge-v1");
        await project(page).getByText("CurseForge", { exact: true }).waitFor();
        await page.evaluate(() => window.finishOldSearch());
        await page.evaluate(() => new Promise(requestAnimationFrame));
        assert.equal(await rows.count(), 1);
        assert.equal(await pane.evaluate((el) => el.scrollTop), 0);
      } else {
        await rows.nth(59).waitFor();
        await wheel(6000);
        await page.waitForFunction(() => {
          const el = document.querySelector(".center-pane");
          return el.scrollTop + el.clientHeight >= el.scrollHeight - 1;
        });
        await wheel(6000);
        await page.evaluate(() => new Promise(requestAnimationFrame));
        assert.equal(await rows.count(), 60);
      }
      assert.deepEqual(await offsets(), [20, 20, 40]);
      assert.deepEqual(await readShell(), start);
      await page.close();
    }
    {
      const page = await casePage(browser, { viewport: { width: 900, height: 620 } });
      await setup(page, "mod", { mixedSlow: true });
      assert.equal(await page.getByLabel("来源", { exact: true }).inputValue(), "all");
      const rows = page.locator(".catalog-row");
      await rows.nth(19).waitFor();
      assert.deepEqual(await rows.locator(".project-title > span").allTextContents().then(v=>v.slice(0,4)),
        ["modrinth-v2-0","curseforge-v1-0","modrinth-v2-1","curseforge-v1-1"]);
      const first = await rows.first().innerText();
      const pane = page.locator(".center-pane");
      await pane.evaluate((el) => el.scrollTo(0, el.scrollHeight));
      await page.waitForFunction(() => typeof window.releaseSlowPage === "function");
      await rows.filter({ hasText: "modrinth-v2-19" }).waitFor();
      assert.equal(await rows.filter({ hasText: "curseforge-v1-19" }).count(), 0);
      assert.equal(await rows.first().innerText(), first);
      await page.evaluate(() => window.releaseSlowPage());
      await rows.nth(39).waitFor();
      while ((await rows.count()) < 100) {
        const previous = await rows.count();
        await pane.evaluate((el) => el.scrollTo(0, el.scrollHeight));
        await page.waitForFunction((n) => document.querySelectorAll(".catalog-row").length > n, previous);
      }
      const keys = (await calls(page, "search_resources")).map(({request:r}) => [r.source,r.page.offset,r.page.limit].join("/"));
      assert.equal(new Set(keys).size, keys.length);
      await page.close();
    }
    for (const context of [true,false]) {
      const page = await casePage(browser);
      await setup(page, "mod", { savedSource:"modrinth-v2", context});
      await page.getByRole("button", {name:"想试试 钠",exact:true}).first().click();
      await page.getByRole("status").filter({hasText:"加入"}).waitFor();
      assert.equal(await page.getByRole("button",{name:"想试试 钠",exact:true}).first().getAttribute("aria-pressed"), "true");
      const [saved] = await calls(page,"set_resource_bookmark");
      assert.equal(saved.instanceId,context ? "instance-a" : undefined);
      assert.equal((await calls(page,"start_download")).length,0);
      await page.getByRole("button",{name:"想试试",exact:true}).click();
      const shelf=page.getByRole("dialog");
      await shelf.getByRole("button",{name:"钠",exact:true}).waitFor();
      await shelf.getByRole("button",{name:"移除收藏 钠",exact:true}).click();
      await shelf.getByText(/点条目右侧的书签/).waitFor();
      await page.keyboard.press("Escape");
      await page.getByRole("button",{name:"想试试 钠",exact:true,pressed:false}).first().waitFor();
      await page.close();
    }
    console.log("resource scrolling passed: prefetch, single retry, stale source, detail return, fixed shell");
    {
      const page = await casePage(browser);
      await page.route("**/test-cover.png", (route) =>
        route.fulfill({
          contentType: "image/svg+xml",
          body: '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><rect width="24" height="24" fill="#83bd65"/></svg>',
        }),
      );
      await setup(page, "mod", { savedSource:"modrinth-v2", empty: true });
      await project(page).waitFor();
      assert.equal(
        (await calls(page, "search_resources"))[0].request.search,
        "",
      );
      assert.equal(
        (await calls(page, "search_resources"))[0].request.game_version,
        undefined,
      );
      await project(page).getByText("Sodium", { exact: true }).waitFor();
      assert.match(
        await project(page).innerText(),
        /1\.20\.1 – 1\.21\.1[\s\S]*12\.5万[\s\S]*Modrinth/,
      );
      await page.waitForFunction(
        () => document.querySelector(".project-cover img")?.naturalWidth > 0,
      );
      await page.locator(".catalog-row").filter({ hasText: "Other project" }).waitFor();
      assert.equal(
        (await calls(page, "search_resources")).at(-1).request.page.offset,
        20,
      );
      const search = page.getByRole("searchbox", { name: "搜索模组" });
      for (const term of ["钠", "Sodium"]) {
        await search.fill(term);
        await search.press("Enter");
        await page.getByRole("heading", { name: "搜索结果" }).waitFor();
        await project(page).waitFor();
        assert.equal(
          (await calls(page, "search_resources")).at(-1).request.search,
          term,
        );
      }
      await project(page).click();
      await page.getByRole("link", { name: "查看 Modrinth" }).click();
      await page.getByRole("link", { name: "MC 百科", exact: true }).click();
      await page.waitForFunction(
        () =>
          window.calls.filter((call) => call.cmd === "plugin:opener|open_url")
            .length === 2,
      );
      assert.deepEqual(
        (await calls(page, "plugin:opener|open_url")).map((call) => call.url),
        [
          "https://modrinth.com/mod/sodium",
          "https://www.mcmod.cn/class/2785.html",
        ],
      );
      await version(page).selectOption("1.20.1");
      await page.getByRole("button", { name: /稳定发行版/ }).click();
      await page
        .getByText("还没有适配 Minecraft 1.20.1", { exact: false })
        .waitFor();
      assert.equal(
        await page.getByRole("button", { name: "开始下载" }).isDisabled(),
        true,
      );
      await page.getByRole("button", { name: "取消", exact: true }).click();
      await back(page).click();
      assert.equal(await search.inputValue(), "Sodium");
      assert.equal(
        await project(page).evaluate((row) => row === document.activeElement),
        true,
      );
      assert.equal((await calls(page, "start_download")).length, 0);
      await page.close();
    }

    for (const [category, wire, kind] of [
      ["mod", "mod", "mods"],
      ["shader", "shader_pack", "shader_packs"],
      ["resourcepack", "resource_pack", "resource_packs"],
      ["datapack", "data_pack", "data_packs"],
      ["modpack", "modpack", null],
    ]) {
      const page = await casePage(browser);
      await setup(page, category, { savedSource:"modrinth-v2", naming: category === "mod" ? "prefix" : "original", context: category === "mod" });
      await project(page).click();
      await version(page).selectOption("1.20.1");
      if (category === "mod") {
        const loader = page.getByLabel("加载器", { exact: true });
        await loader.selectOption("forge");
        await page.getByRole("button", { name: /测试发行版/ }).waitFor();
        assert.equal(
          await page.getByRole("button", { name: /稳定发行版/ }).count(),
          0,
        );
        await loader.selectOption("fabric");
      }
      if (category === "modpack") {
        const list = page.getByRole("list", { name: "发行版（最新优先）" });
        await list.getByText("正式版", { exact: true }).waitFor();
        assert.deepEqual(
          await list.locator(".release-channel").allTextContents(),
          ["测试版 · Alpha", "正式版", "测试版 · Beta"],
        );
        await page.getByRole("button", { name: "查看更多发行版" }).click();
        await list.getByText("早期发行版", { exact: true }).waitFor();
        assert.equal(
          (await calls(page, "list_resource_files")).at(-1).request.page.offset,
          30,
        );
      }
      await page.getByRole("button", { name: /稳定发行版/ }).click();
      await page.getByText("查看项目依赖（2）").click();
      await page.getByText("必需依赖：needed", { exact: true }).waitFor();
      const confirmation = page.getByRole("dialog");
      if (kind) {
        assert.equal(await confirmation.getByRole("textbox").count(), 0);
      } else {
        await confirmation
          .getByRole("textbox", { name: /版本名称/ })
          .fill("我的测试版本");
        await confirmation
          .getByRole("textbox", { name: /安装器 Java/ })
          .fill("C:/Java/bin/java.exe");
      }
      if (category === "datapack") {
        assert.equal(
          await page.getByRole("button", { name: "开始下载" }).isDisabled(),
          true,
        );
        await page.getByLabel("目标世界").selectOption("TestWorld");
      }
      await page
        .getByRole("button", {
          name: kind ? "开始下载" : "下载整合包并安装",
          exact: true,
        })
        .click();
      if (!kind) {
        await page.getByRole("button", { name: "查看下载任务" }).click();
        await page.waitForFunction(() => location.hash === "#downloads");
        await page.getByRole("button", { name: "重试失败内容", exact: true }).click();
        await page.waitForFunction(() =>
          window.calls.some((call) => call.cmd === "retry_download" && call.args.id === "pack-task"),
        );
        const submissions = (await calls(page, "start_download")).map(({ recipe }) => recipe);
        assert.equal(submissions.length, 1, "retry does not enqueue the pack again");
        assert.equal(submissions[0].kind, "online_pack");
        assert.equal(submissions[0].request.pack.name, "我的测试版本");
        assert.equal(submissions[0].request.pack.file_id, "file");
        assert.equal(submissions[0].request.pack.source, "modrinth-v2");
        assert.equal(submissions[0].request.installer_java, "C:/Java/bin/java.exe");
        assert.deepEqual(await calls(page, "retry_download"), [{ id: "pack-task" }]);
        if (process.env.SCREENSHOT_DIR) {
          await page.screenshot({ path: process.env.SCREENSHOT_DIR + "/download-tasks.png" });
        }
        await page.getByRole("link", { name: "返回浏览" }).click();
        await page.getByRole("heading", { name: /钠 Sodium/ }).waitFor();
        assert.equal(await version(page).inputValue(), "1.20.1");
      } else {
        await page
          .getByRole("status")
          .filter({ hasText: "已将「file." })
          .waitFor();
        const [{ recipe: { kind: recipeKind, request } }] = await calls(page, "start_download");
        assert.equal(recipeKind, "resource");
        assert.equal(request.file_id, "file");
        assert.equal(request.source, "modrinth-v2");
        assert.equal(request.file_stem, undefined);
        assert.equal(request.game_version, "1.20.1");
        assert.equal(request.loader, category === "mod" ? "fabric" : undefined);
        if(category==="mod") assert.deepEqual(request.file_label,{title:"钠",suffix:false});
        assert.deepEqual(request.target, {
          kind,
          instance_id: "instance-a",
          ...(category === "datapack" ? { world_id: "TestWorld" } : {}),
        });
        await page.getByRole("button",{name:"核对本次安装"}).click();
        const receiptReview=page.getByRole("region",{name:"本次文件核对"});
        assert.equal(await page.getByRole("dialog").count(),0);
        assert.equal(await receiptReview.getByRole("button",{name:/移除|停用/}).count(),0);
        await receiptReview.getByText("文件大小和摘要与收据一致。").waitFor();
        await page.evaluate(()=>{window.probeMissing=true});
        await receiptReview.getByRole("button",{name:"重新核对"}).click();
        await receiptReview.getByText("磁盘上未找到收据中的文件。").waitFor();
        await page.getByRole("button",{name:"收起文件核对"}).click();
        await page.getByRole("button",{name:"打开目标实例"}).click();
        assert.equal(new URLSearchParams(new URL(page.url()).hash.split("?")[1]).get("version"),"instance-a");
        await page.getByRole("button",{name:"返回资源详情"}).click();
        await back(page).click();
        await page.getByRole("button", { name: "已安装资源" }).click();
        const managed = page.getByRole("dialog", { name: "已安装资源" });
        await managed
          .getByRole("button", { name: "停用", exact: true })
          .click();
        await managed
          .getByRole("button", { name: "启用", exact: true })
          .waitFor();
        await managed
          .getByRole("button", { name: "移除", exact: true })
          .click();
        await managed
          .getByRole("button", { name: "确认移除", exact: true })
          .click();
        await managed
          .getByText("这个实例还没有通过启动器安装的社区资源。")
          .waitFor();
      }
      assert.equal(
        (await calls(page, "search_resources"))[0].request.category,
        wire,
      );
      for (const { request } of await calls(page, "list_resource_files")) {
        assert.ok(request.page.limit <= 50);
      }
      await page.close();
      console.log("resource flow passed:", category);
    }

    {
      const page = await casePage(browser, {
        viewport: { width: 900, height: 640 },
      });
      await setup(page, "mod", { savedSource:"modrinth-v2", curseforgeRestricted: true });
      await page.locator(".catalog-row").filter({ hasText: "Other project" }).waitFor();
      await page
        .getByLabel("来源", { exact: true })
        .selectOption("curseforge-v1");
      await project(page).getByText("CurseForge", { exact: true }).waitFor();
      assert.equal(
        await page.locator(".catalog-row").filter({ hasText: "Other project" }).count(),
        0,
      );
      const searches = await calls(page, "search_resources");
      assert.equal(searches.at(-1).request.source, "curseforge-v1");
      assert.equal(searches.at(-1).request.page.offset, 0);
      await project(page).click();
      await version(page).selectOption("1.20.1");
      await page.getByRole("button", { name: /稳定发行版.*来源受限/ }).click();
      const dialog = page.getByRole("dialog");
      assert.equal(
        await dialog.getByRole("button", { name: "开始下载" }).count(),
        0,
      );
      await dialog.getByRole("button", { name: "查看 CurseForge" }).click();
      await page.waitForFunction(() =>
        window.calls.some(({ cmd }) => cmd === "plugin:opener|open_url"),
      );
      assert.equal(
        (await calls(page, "plugin:opener|open_url")).at(-1).url,
        "https://www.curseforge.com/minecraft/mc-mods/sodium",
      );
      await dialog
        .getByRole("button", { name: "关闭", exact: true })
        .last()
        .click();
      await page.getByRole("button", { name: /下一版试验/ }).click();
      await dialog.getByRole("button", { name: "开始下载" }).click();
      await page
        .getByRole("status")
        .filter({ hasText: "已将「alpha.jar」" })
        .waitFor();
      const files = await calls(page, "list_resource_files");
      const [{ recipe: install }] = await calls(page, "start_download");
      assert.equal(files.at(-1).request.source, "curseforge-v1");
      assert.equal(install.request.source, "curseforge-v1");
      assert.equal(install.request.file_id, "alpha");
      await page.close();
      console.log(
        "CurseForge switch, restricted file and original filename passed",
      );
    }

    {
      const page = await casePage(browser);
      await setup(page, "mod", {savedSource:"modrinth-v2"});
      await page.evaluate(() => {
        location.hash = "#download?category=mod&instance=missing-instance";
      });
      await page.getByText("原实例当前不可用于安装", { exact: false }).waitFor();
      await project(page).click();
      await version(page).selectOption("1.20.1");
      await page.getByRole("button", { name: /稳定发行版/ }).click();
      const dialog = page.getByRole("dialog");
      assert.equal(await dialog.getByLabel("目标实例").inputValue(), "");
      assert.equal(await dialog.getByRole("button", { name: "开始下载" }).isDisabled(), true);
      assert.equal((await calls(page, "start_download")).length, 0);
      await page.close();
    }

    if (process.env.RESOURCE_CATALOG_SAMPLE && process.env.SCREENSHOT_DIR) {
      const sample = JSON.parse(
        await readFile(process.env.RESOURCE_CATALOG_SAMPLE, "utf8"),
      );
      const page = await casePage(browser, {
        viewport: { width: 1280, height: 800 },
      });
      await setup(page, "mod", { savedSource:"modrinth-v2", sample });
      const firstRow = page.locator(".catalog-row").first();
      await firstRow.waitFor();
      await page.waitForFunction(() => {
        const cover = document.querySelector(".catalog-row img");
        return (
          cover?.naturalWidth > 0 && cover.getBoundingClientRect().height >= 42
        );
      });
      const screenshot = (name) =>
        page.screenshot({
          path: resolve(process.env.SCREENSHOT_DIR, name + ".png"),
          animations: "disabled",
        });
      await screenshot("download-center-catalog");
      await page.setViewportSize({ width: 900, height: 640 });
      await screenshot("download-center-compact");
      assert.ok(
        await page
          .locator(".main-content")
          .evaluate((element) => element.scrollWidth <= element.clientWidth),
      );
      await page.setViewportSize({ width: 1280, height: 800 });
      await page.evaluate(
        () => (document.documentElement.dataset.theme = "light"),
      );
      await screenshot("download-center-light");
      await page.evaluate(
        () => (document.documentElement.dataset.theme = "dark"),
      );
      const sodium = page.getByRole("button", { name: /钠 Sodium/ });
      await sodium.click();
      await page.locator(".release-row").first().waitFor();
      assert.ok(
        await page
          .locator(".community-detail")
          .evaluate((element) => element.clientWidth > 700),
      );
      await page.waitForFunction(
        () => document.querySelector(".community-detail img")?.naturalWidth > 0,
      );
      await screenshot("download-center-detail");
      await page.locator(".release-row").first().click();
      await page.getByRole("dialog").waitFor();
      await screenshot("download-center-confirm");
      await page.close();
    }
  }
} catch (error) {
  await recordFailure(browser);
  throw error;
} finally {
  await browser.close();
}
