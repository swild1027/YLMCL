import {casePage,recordFailure} from "./caseTrace.mjs";
// Run against pnpm dev:native. IPC fixtures exercise the UI, not disk operations.
import {verifyWorkbench} from "./verifyWorkbench.mjs";
import { verifyLaunchDefaults } from "./verifyLaunchDefaults.mjs";
import { verifyModJourney } from "./verifyModJourney.mjs";
import assert from "node:assert/strict";
import path from "node:path";
import { createRequire } from "node:module";

const { chromium } = createRequire(import.meta.url)(
  process.env.PLAYWRIGHT_MODULE || "playwright",
);
const browser = await chromium.launch({
  executablePath: process.env.BROWSER_EXECUTABLE,
  headless: true,
});
try {
  const page = await casePage(browser, {
    viewport: { width: 1200, height: 840 },
    colorScheme: "light",
  });
  page.setDefaultTimeout(10000);
  const automaticCover = "test-game/vanilla/cover.png";
  const customCover = "test-profile/自选封面.png";
  const chosenCover = "test/所选图片.png";
  const coverRequests = [];
  await page.route("http://versioncover.localhost/**", (route) => {
    coverRequests.push(new URL(route.request().url()));
    return route.fulfill({
      contentType: "image/png",
      headers: { "access-control-allow-origin": "*" },
      body: Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+j4TcAAAAASUVORK5CYII=", "base64"),
    });
  });
  await page.addInitScript(({ automaticCover, customCover, chosenCover }) => {
    let selected = "vanilla";
    let useCustomCover = false;
    const instances = ["vanilla", "fabric"].map((id) => ({
      schema_version: 1,
      id,
      name: id === "fabric" ? "林间小屋" : "原版存档",
      game_dir: "test-game/" + id,
      source: { kind: "official", id: "official" },
      components: [
        { id: "game", version: "1.20.1" },
        ...(id === "fabric" ? [{ id, version: "0.15" }] : []),
      ],
      identity: { name: "Miner", uuid: "fixture" },
      install_revision: 1,
      installed: true,
      selected: false,
      created_unix_ms: 0,
      updated_unix_ms: 0,
    }));
    instances.push({
      ...instances[0],
      id: "orphan",
      name: "已登记但暂无目录池",
      source: { kind: "local", id: "local-version" },
    });
    let scanNumber = 0;
    let scanId;
    let scanScope;
    let scannedRoot;
    let launchDefaults = { java:{kind:"auto"}, window:{mode:"default"} };
    let launcherSettings = {
      sources: {
        file_downloads: "official_first",
        version_list: "official_first",
      },
      download: { concurrency: "guarded", speed_limit: "unlimited" },
    };
    let addedRoot;
    const mod = (id, file, enabled) => ({
      row_id: id,
      file_name: file,
      relative_path: "mods/" + file,
      disk_path: "test/fabric/mods/" + file + (enabled ? "" : ".disabled"),
      enabled,
      managed: id === "active",
      size_bytes: 10,
      metadata: {
        name: file,
        version: "1.0",
        source: "fabric_mod_json",
        mod_ids: [id],
        contained_mods: [id, id + "-nested"],
      },
    });
    let mods = [
      mod("active", "sodium.jar", true),
      mod("inactive", "lithium.jar", false),
    ];
    if (location.search === "?mod-journey") {
      mods = [
        ["sodium", "Sodium", "0.5.11", "优化客户端区块渲染", true],
        ["iris", "Iris", "1.7.6", "光影包支持 · " + "Long release information and rendering details. ".repeat(9), true],
        ["lithium", "Lithium", "0.11.3", "优化游戏逻辑", true],
        ["map", "Xaero’s Minimap", "24.7.1", "小地图与路径标记", false],
      ].map(([id, name, version, description, enabled]) => {
        const row = mod(id, id + ".jar", enabled);
        return { ...row, metadata: { ...row.metadata, name, version, description } };
      });
    }
    let choseMod = false;
    let updateChecks = 0;
    let applyAttempts = 0;
    const root = (name, broken = false) => ({
      pool: {
        pool_id: name,
        kind: "discovered",
        root: "test/" + name,
        name,
        version_count: 1,
      },
      versions: [
        {
          version_id: "same",
          display_name: "同名版本",
          version_dir: "test/" + name + "/versions/same",
          category: broken ? "broken" : "vanilla",
          cover: { kind: broken ? "broken" : "vanilla" },
          json_valid: !broken,
          client_jar_present: false,
          supported: !broken,
          issues: broken
            ? [{ code: "missing_parent", message: "缺少父版本" }]
            : [],
        },
      ],
    });
    const managed = (refreshed) => {
      const value = root("受管池", refreshed);
      value.pool.kind = "managed";
      value.pool.pool_id = "fabric";
      value.versions[0].display_name = "受管磁盘版本";
      value.versions[0].instance_id = "fabric";
      if (!refreshed) {
        value.versions[0].category = "mod_capable";
        value.versions[0].cover = { kind: "loader_default" };
        value.versions[0].loader = "fabric";
      }
      return value;
    };
    let cancelled = false;
    const settingsByInstance = new Map([
      [
        "fabric",
        {
          disable_mod_updates: false,
          java: { kind: "path", path: "test/java.exe" },
        },
      ],
    ]);
    window.calls = [];
    const tasks = new Map();
    const moments = new Map();
    window.__TAURI_INTERNALS__ = {
      metadata: {
        currentWindow: { label: "main" },
        currentWebview: { label: "main" },
      },
      transformCallback: () => 1,
      convertFileSrc: (path, protocol) => `http://${protocol}.localhost/${encodeURIComponent(path)}`,
      invoke: async (command, args) => {
        args = args && JSON.parse(JSON.stringify(args));
        window.calls.push({ command, args });
        const request = args?.request;
        if(command==="list_versions" && location.search==="?workbench")return {versions:[{id:"1.21.1",kind:"release",released:"2026-01-01"}]};
        switch (command) {
          case "read_workspace_feed":if(args.address==="https://fixtures.invalid/home")return {format:"ylmcl-home/1",layout:{library:true,resources:false,order:"library",note:"订阅营地"}};if(args.address==="https://fixtures.invalid/notices")return {format:"ylmcl-notices/1",version:"0.3.0",announcements:[{id:"1",title:"重要维护",text:"示例来源",important:true},{id:"2",title:"普通消息",text:"示例"}]};throw Error("订阅源返回 HTTP 503");
          case "newer_launcher_version": return args.candidate === "0.3.0" && args.current === "0.2.0-beta.1";
          case "plugin:app|version":return "0.2.0-beta.1";
          case "resource_install_name": return args.label?.suffix ? args.original.replace(/(\.[^.]+)$/," ["+args.label.title+"]$1") : args.original;
          case "workspace_paths":return {version:"0.2.0-beta.1",data:"test/data",logs:"test/logs",cache:"test/cache",instances:"test/instances",exists:(args.check??[]).map(()=>false)};
          case "portable_settings":return window.workbenchRestored??{transfers:launcherSettings,isolation:"off",window:{mode:"default"},memory:null,gc:null,window_title:null};
          case "restore_portable_settings":window.workbenchRestored=args.prefs;return null;
          case "save_preferences_file":window.workbenchExport=args.contents;return true;
          case "player_tool": {
            const rows = moments.get(request.instance_id) ?? [];
            if (request.op === "list_moments") return {kind: "moments", value: rows};
            if (request.op === "pin_moment") {
              const moment = {id: request.id, note: request.note, created_ms: 1000};
              moments.set(request.instance_id, [...rows, moment]);
              return {kind: "moment", value: moment};
            }
            throw Error("unexpected player operation");
          }
          case "resource_bookmarks":
            return [];
          case "active_downloads":
            return {
              tasks: [],
              latest_finished: null,
              java_revision: 0,
              revision: tasks.size,
            };
          case "download_history":
            return { tasks: [], next_offset: null, issues: [] };
          case "wait_download":
            return tasks.get(args.id);
          case "list_java":
            return { runtimes: [], failures: 0 };
          case "choose_java_executable":
            return "test/chosen-java.exe";
          case "choose_local_modpack":
            return "test/pack.mrpack";
          case "list_instances":
            if(location.search==="?many-instances") return { instances:Array.from({length:300},(_,i)=>({...instances[0],id:"many-"+i,name:"实例 "+String(i).padStart(3,"0")})),selected_instance_id:"many-0" };
            return {
              instances: instances.map((instance) => ({
                ...instance,
                play_note: settingsByInstance.get(instance.id)?.play_note,
                name:
                  settingsByInstance.get(instance.id)?.display_name ??
                  instance.name,
              })),
              selected_instance_id: selected,
            };
          case "version_scan_bootstrap":
            return { should_auto_scan: scanNumber === 0 };
          case "list_version_pools":
            if (window.poolReadBlocked) throw { message: "受控版本池读取失败" };
            return {
              pools: [
                root("根目录 A"),
                ...(cancelled ? [root("根目录 B", true)] : []),
                managed(false),
                ...(scannedRoot ? [scannedRoot] : []),
                ...(addedRoot ? [addedRoot] : []),
              ],
            };
          case "start_version_scan":
            scanId = "scan-" + ++scanNumber;
            scanScope = request.include_fixed_volumes
              ? "fixed_volumes"
              : "known_roots";
            return { scan_id: scanId, reused: false };
          case "version_scan_status": {
            if (args.scanId === "scan-2" && !scannedRoot) {
              scannedRoot = root("新发现目录");
              scannedRoot.versions[0].instance_id = "scanned";
              scannedRoot.versions[0].display_name = "新扫描实例";
              instances.push({
                ...instances[2],
                id: "scanned",
                name: "新扫描实例",
              });
            }
            return {
              scan_id: args.scanId,
              state:
                args.scanId === "scan-1"
                  ? cancelled
                    ? "cancelled"
                    : "scanning"
                  : "completed",
              scope: scanScope,
              directories_visited: 12,
              pools: [root("根目录 B", true)],
            };
          }
          case "cancel_version_scan":
            cancelled = true;
            return { scan_id: "scan-1", cancelled: true };
          case "choose_version_root":
            return "test/手选根";
          case "add_version_root": {
            const added = root("手选根");
            added.versions[0].instance_id = "external";
            added.versions[0].display_name = "外部版本";
            added.versions[0].cover = {
              kind: "player_image",
              image_path: "test/手选根/versions/same/.ylmcl/cover.png",
            };
            instances.push({
              ...instances[2],
              id: "external",
              name: "外部版本",
            });
            addedRoot = added;
            return added;
          }
          case "start_instance_install":
            throw { message: "缺少待补全的父版本文件" };
          case "local_version_delete_preview":
            return {
              instance_id: request.instance_id,
              version_id: "same",
              game_root: "test/手选根",
              version_dir: "test/手选根/versions/same",
              version_dir_exists: true,
            };
          case "delete_local_version":
            addedRoot = undefined;
            instances.splice(
              instances.findIndex(({ id }) => id === request.instance_id),
              1,
            );
            selected = "vanilla";
            return {
              instance_id: request.instance_id,
              deleted_path: request.confirmed_path,
            };
          case "choose_version_launch_script":
            return "test/chosen.cmd";
          case "export_version_launch_script":
            return { target_path: "test/generated.cmd" };
          case "open_version_directory":
            if (args.directory === "saves") throw { message: "存档目录不存在" };
            return null;
          case "version_mods_shared":
            return args.instanceId === "external";
          case "get_version_cover":
            if (args.instanceId === "vanilla") {
              return useCustomCover
                ? { kind: "custom_image", image_path: customCover }
                : { kind: "player_image", image_path: automaticCover };
            }
            return args.instanceId === "external" && addedRoot
              ? addedRoot.versions[0].cover
              : {
                  kind:
                    args.instanceId === "fabric" ? "loader_default" : "vanilla",
                };
          case "choose_version_cover":
            return chosenCover;
          case "set_version_cover":
            useCustomCover = args.path === chosenCover;
            return null;
          case "host_memory_capacity":
            if (location.search === "?memory-read-error" && !window.memoryReadRecovered) throw new Error("受控内存读取失败");
            return {total_mb:16384,available_mb:4096,max_fixed_mb:16384};
          case "get_launch_defaults":return structuredClone(launchDefaults);
          case "save_launch_defaults":
            if (JSON.stringify(args.expected)!==JSON.stringify(launchDefaults)) throw new Error("偏好已更改");
            launchDefaults=structuredClone(args.defaults);
            return null;
          case "version_memory_preview":
            return {
              total_mb: 16384,
              available_mb: 4096,
              max_fixed_mb: 16384,
              allocated_mb: args.memory === "auto" ? 8192 : (launchDefaults.memory?.fixed?.megabytes ?? 4096),
            };
          case "get_version_settings":
            if (window.failVersionSettings) {
              throw { message: "受控版本设置读取失败" };
            }
            return {
              instance_id: request.instance_id,
              settings: settingsByInstance.get(request.instance_id) ?? {},
              updated_unix_ms: 1,
            };
          case "set_play_note": {
            const old=settingsByInstance.get(args.instanceId) ?? {};
            if ((old.play_note??null) !== (args.previous??null)) throw Error("便签已修改");
            const settings={...old,play_note:args.note||undefined};
            settingsByInstance.set(args.instanceId,settings);
            return {settings,instance_id:args.instanceId,updated_unix_ms:3};
          }
          case "set_version_settings":
            if(window.refuseRepairSave)throw {message:"受控保存失败"};
            settingsByInstance.set(request.instance_id, request.settings);
            return {
              instance_id: request.instance_id,
              settings: request.settings,
              updated_unix_ms: 2,
            };
          case "select_instance":
            selected = request.instance_id;
            return { selected_instance_id: selected, isolation_policy: "off", settings: launcherSettings };
          case "launcher_state":
            return { isolation_policy: "off", settings: launcherSettings };
          case "set_launcher_settings":
            launcherSettings = request.settings;
            return { isolation_policy: "off", settings: launcherSettings };
          case "list_accounts":
            return {
              accounts: [
                {
                  account_id: "known-account",
                  player_name: "Fixture Player",
                  player_uuid: "fixture",
                  needs_reauth: false,
                },
              ],
            };
          case "launch_attempts":
            return (window.attempts || []).filter((r) => r.instance_id === args.instanceId);
          case "launch_instance":
            if (window.diskFull) {
              const error = { code: "install_failed", message: "disk full" };
              (window.attempts ||= []).push({ id: args.attemptId, instance_id: args.instanceId,
                started_unix_ms: Date.now(), finished: true, session_id: null, java_task_id: null, error });
              throw error;
            }
            return { state: "exited" };
          case "list_instance_sessions": {
            const status = window.sessionStatus;
            if (status === "unavailable") throw { code: "network", message: "受控状态查询中断" };
            return { sessions: [{
              session_id: "previous-run", instance_id: args.instanceId,
              state: status ? "started" : "exited", pid: 1245, started_unix_ms: 100,
              process_alive: status === "live", ...(status ? {} : { exit_code: 0 }),
            }] };
          }
          case "instance_log_tail":
            return "[fixture] Minecraft session finished\n";
          case "get_appearance":
            return {
              target: args.target,
              display_name: "Steve",
              model: "classic",
              source: "default",
            };
          case "list_local_mods":
            return {
              instance_id: request.instance_id,
              mods_dir: "test/fabric/mods",
              rows: window.largeModFixture
                ? Array.from({ length: 10000 }, (_, i) => mod("m"+i, "mod-"+i+".jar", true))
                : mods,
            };
          case "set_local_mod_enabled": {
            if (window.rejectToggle) throw new Error("无法写入测试文件");
            const row = mods.find(({ row_id }) => row_id === request.row_id);
            row.enabled = request.enabled;
            return row;
          }
          case "remove_local_mod":
            mods = mods.filter(({ row_id }) => row_id !== request.row_id);
            return {
              instance_id: request.instance_id,
              row_id: request.row_id,
              removed: true,
            };
          case "check_local_mod_updates":
            updateChecks += 1;
            return {
              rows: [
                {
                  row_id: "active",
                  source_id: "modrinth-v2",
                  project_id: "source-project",
                  current_file_id: "file-old",
                  state: "update_available",
                  candidate: {
                    version_number: "1.1",
                    file_name: "sodium-next.jar",
                    version_id: "release-next",
                    file_id: "file-next",
                    ...(updateChecks > 1
                      ? {
                          checksum: {
                            algorithm: "sha1",
                            value: "a".repeat(40),
                          },
                        }
                      : {}),
                  },
                },
                { row_id: "inactive", state: "source_unknown" },
              ],
              unverified_rows: 1,
            };
          case "pack_update_preview": {
            const conflict = !window.previewedConflict;
            window.previewedConflict = true;
            return {
              binding:{instance_id:args.instanceId,previous_source:"original",candidate_sha1:"b".repeat(40)},
              same_archive:false,game:"1.20.1",compared_paths:true,added:[],absent:[],same_path:1,
              merge_token:conflict?null:"reviewed",
              differences:[{path:"config/"+("long-file-".repeat(12))+"options.toml",action:conflict?"conflict":"player_changed"}],
            };
          }
          case "pack_reserve_estimate": return {archive_bytes:6000,declared_bytes:12000};
          case "platform_pack_origin":
            return args.instanceId === "orphan" ? {source:"modrinth-v2",project_id:"known-project",version_id:"installed-version",file_id:"original-file",archive_sha1:"a".repeat(40)} : null;
          case "start_download": {
            if (args.recipe.kind === "online_pack") {
              window.originalPackSubmission=args.recipe.request.pack;
              return {task_id:"exact-rebuild",state:"running"};
            }
            if (args.recipe.kind !== "mod_update")
              throw Error("unexpected recipe " + args.recipe.kind);
            const request = args.recipe.request;
            const taskId = "mod-update-" + ++applyAttempts;
            const row = mods.find(({ row_id }) => row_id === request.row_id);
            if (applyAttempts > 1) row.metadata.version = "1.1";
            const task = {
              task_id: taskId,
              state: applyAttempts === 1 ? "failed" : "succeeded",
              error:
                applyAttempts === 1 ? { message: "现有 JAR 正被占用" } : null,
              result:
                applyAttempts > 1
                  ? { instance_id: request.instance_id, row }
                  : null,
            };
            tasks.set(taskId, task);
            return task;
          }
          case "choose_local_mod":
            if (!choseMod) {
              choseMod = true;
              return null;
            }
            return "test/new.jar";
          case "install_local_mod": {
            const row = mod("new", "new.jar", true);
            mods.push(row);
            return row;
          }
          case "choose_version_zip":
            return "test/chosen.zip";
          case "export_version_zip":
            await new Promise(resolve => { window.finishExport = resolve; });
            return {
              instance_id: request.instance_id,
              path: "test/generated.zip",
              entries: 3,
              bytes: 20,
            };
          default:
            return 1;
        }
      },
    };
  }, { automaticCover, customCover, chosenCover });
  await page.goto(
    (process.env.FRONTEND_URL || "http://127.0.0.1:1420") + "/#home",
  );
  await page.waitForFunction(() =>
    window.calls.some(({ command }) => command === "version_scan_status"),
  );
  const choices = page.getByRole("region", { name: "我的实例" });
  const resources = page.getByRole("region", { name: "探索资源" });
  await choices.getByRole("button", { name: /^林间小屋/ }).click();
  await page.getByRole("region", { name: "当前实例 林间小屋" }).waitFor();
  assert.equal(await resources.getByRole("link", { name: /^模组/ }).getAttribute("href"), "#download?category=mod&instance=fabric");
  assert.equal(await resources.getByRole("link", { name: /^整合包/ }).getAttribute("href"), "#download?category=modpack");
  await choices.getByRole("button", { name: /^原版存档/ }).click();
  await page.getByRole("region", { name: "当前实例 原版存档" }).waitFor();
  await page.evaluate(() => { window.poolReadBlocked = true; });
  await page.getByRole("link", { name: "游戏实例" }).click();
  await page.getByRole("heading", { name: "游戏实例", exact: true }).waitFor();
  await page.getByRole("navigation", { name: "主导航" }).waitFor();
  assert.equal(await page.getByRole("button", { name: "后退" }).count(), 0);
  const library = page.getByRole("region", { name: "游戏实例", exact: true });
  await library.getByText(/受控版本池读取失败/).waitFor();
  await page.evaluate(() => { window.poolReadBlocked = false; });
  await library.getByRole("button", { name: "重新读取版本库" }).click();
  await library.getByText(/受控版本池读取失败/).waitFor({ state: "hidden" });
  const picker = library.getByRole("button", { name: /^版本池：/ });
  const options = library.getByRole("group", { name: "切换版本池" });
  const more = name => page.getByRole("button", {name: "更多操作：" + name, exact: true}).click();
  const fold = name => page.locator("summary").filter({ hasText: new RegExp("^" + name + "$") }).click();
  const selectPool = async (name) => {
    await picker.click();
    await options.getByRole("button", { name }).click();
    assert.equal(await picker.getAttribute("aria-expanded"), "false");
  };
  // Choosing a managed instance on Home must not filter the initial library.
  await library.getByRole("button", { name: "版本池：全部实例" }).waitFor();
  await library.getByText("原版存档", { exact: true }).waitFor();
  await library.getByText("已登记但暂无目录池", { exact: true }).waitFor();
  assert.equal(await library.locator(".version-row").count(), 3);
  assert.equal(await picker.getAttribute("aria-expanded"), "false");
  await picker.click();
  await options.getByRole("button", { name: /^根目录 A/ }).waitFor();
  const menu = library.locator(".version-pool-menu");
  assert.equal(await picker.getAttribute("aria-expanded"), "true");
  await picker.press("Escape");
  assert.equal(await picker.getAttribute("aria-expanded"), "false");
  assert.ok(
    await menu.evaluate(
      (element) => getComputedStyle(element).transitionDuration !== "0s",
    ),
  );
  await menu.evaluate((element) =>
    Promise.all(element.getAnimations().map((animation) => animation.finished)),
  );
  assert.equal(
    await menu.evaluate((element) => element.getBoundingClientRect().height),
    0,
  );
  assert.ok(await menu.evaluate((element) => element.inert));

  await picker.focus();
  await picker.press("Enter");
  await options.waitFor();
  await picker.press("Tab");
  await page.keyboard.press("Escape");
  assert.equal(await picker.getAttribute("aria-expanded"), "false");
  assert.ok(
    await picker.evaluate((element) => element === document.activeElement),
  );
  await picker.click();
  await library.getByRole("heading", { name: "游戏实例", exact: true }).hover();
  assert.equal(await picker.getAttribute("aria-expanded"), "true");
  await picker.press("Escape");

  await selectPool(/^根目录 A/);
  await library.getByText("同名版本", { exact: true }).waitFor();
  assert.equal(await library.getByText("原版存档", { exact: true }).count(), 0);
  assert.equal(
    await library.getByText("缺少父版本", { exact: true }).count(),
    0,
  );
  await selectPool(/^根目录 B/);
  await library.getByText("缺少父版本", { exact: true }).waitFor();
  assert.equal(await library.locator(".version-row").count(), 1);

  const search = library.getByRole("textbox", { name: "查找版本" });
  await search.fill("原版存档");
  await library.getByText("没有匹配的版本。", { exact: false }).waitFor();
  await search.fill("");
  await library.getByText("缺少父版本", { exact: true }).waitFor();
  await selectPool(/^YLMCL 管理版本/);
  await library.getByText("原版存档", { exact: true }).waitFor();
  assert.equal(await library.locator(".version-row").count(), 2);
  await selectPool(/^全部实例/);
  await search.fill("已登记但暂无目录池");
  await library.getByText("已登记但暂无目录池", {exact:true}).waitFor();
  assert.equal(await library.locator(".version-row").count(), 1);
  await search.fill("");

  await page.getByRole("button", { name: "取消扫描" }).click();
  await library.getByText("查找本机版本", { exact: true }).click();
  await page.getByRole("status").filter({ hasText: "扫描已取消" }).waitFor();
  await library
    .getByRole("button", { name: "扫描已知目录", exact: true })
    .click();
  await library
    .getByRole("status")
    .filter({ hasText: "扫描完成 · 已知目录" })
    .waitFor();
  await library.getByText("新扫描实例", { exact: true }).waitFor();
  await library.getByRole("button", { name: "深度扫描", exact: true }).click();
  await library
    .getByRole("status")
    .filter({ hasText: "扫描完成 · 固定磁盘" })
    .waitFor();
  await page.getByRole("button", { name: "导入整合包", exact: true }).click();
  const importDialog = page.getByRole("dialog", { name: "导入本地整合包" });
  await importDialog.getByRole("button", { name: "浏览：整合包文件" }).click();
  assert.equal(
    await importDialog.getByLabel("整合包文件", { exact: true }).inputValue(),
    "test/pack.mrpack",
  );
  await importDialog.getByRole("button", { name: "关闭对话框" }).click();
  const onlyFavorites = library.getByRole("button", { name: "仅收藏" });
  await onlyFavorites.click();
  await page.getByRole("button", { name: "添加已有文件夹" }).click();
  await page.getByRole("button", { name: "版本池：手选根" }).waitFor();
  assert.equal(await onlyFavorites.getAttribute("aria-pressed"), "false");
  await selectPool(/^全部实例/);
  await library.getByText("外部版本", { exact: true }).waitFor();
  await selectPool(/^手选根/);
  await page.waitForFunction(() =>
    [...document.querySelectorAll('img.version-cover[src^="http://versioncover.localhost/external?"]')].some(
      (image) => image.naturalWidth > 0,
    ),
  );
  const beforeRow = await page.evaluate(() => window.calls.filter((c) => c.command === "select_instance").length);
  await page.getByRole("button", { name: "外部版本", exact: true }).click();
  await page.getByRole("region", { name: "版本设置", exact: true }).waitFor();
  assert.equal(await page.evaluate(() => window.calls.filter((c) => c.command === "select_instance").length), beforeRow);
  await page.getByRole("button", { name: "游戏实例", exact: true }).click();
  await more("外部版本");
  assert.equal(await page.getByRole("button", { name: /设为首页/ }).count(), 0);
  await page.keyboard.press("Escape");
  await page.getByRole("link", { name: "开始游戏", exact: true }).click();
  await page.getByRole("heading", { name: "开始游戏", exact: true }).waitFor();
  const finder = page.getByLabel("查找实例", {exact:true});
  await finder.fill("外部版本");
  await page.locator(".home-instance-select").filter({hasText:"外部版本"}).click();
  await finder.fill("");
  assert.equal(await page.evaluate(() => window.calls.filter((c) => c.command === "select_instance").length), beforeRow);
  const currentExternal = page.getByRole("region", {
    name: "当前实例 外部版本",
  });
  await currentExternal.getByRole("button", { name: "启动游戏" }).click();
  await currentExternal.getByRole("button", { name: "管理实例" }).click();
  const externalDialog = page.getByRole("region", {
    name: "版本设置",
    exact: true,
  });
  await page.getByRole("heading", { name: "外部版本", exact: true }).waitFor();
  assert.equal(await page.getByRole("dialog").count(), 0);
  await fold("修复与高级管理");
  await externalDialog.getByRole("button", { name: "导出启动脚本" }).click();
  await externalDialog
    .getByText("已导出启动脚本 test/generated.cmd", { exact: true })
    .waitFor();
  await externalDialog.getByRole("region", {name:"游戏文件夹"}).waitFor();
  await externalDialog.getByRole("button", { name: "版本文件夹" }).click();
  await externalDialog.getByRole("button", { name: "存档文件夹" }).click();
  await externalDialog
    .getByRole("alert")
    .filter({ hasText: "存档目录不存在" })
    .waitFor();
  await page.getByRole("link", { name: "开始游戏" }).click();
  await currentExternal
    .getByRole("button", { name: "管理 Mod", exact: true })
    .click();
  await externalDialog
    .getByRole("tab", { name: "Mod 管理", selected: true })
    .waitFor();
  await externalDialog
    .getByRole("status")
    .filter({ hasText: "共享 Mod 目录" })
    .waitFor();
  assert.ok(
    await externalDialog
      .getByRole("button", { name: "从文件安装" })
      .isDisabled(),
  );
  await externalDialog.getByRole("button", { name: "打开文件夹" }).click();
  await more("sodium.jar");
  await externalDialog.getByRole("button", { name: "详情 sodium.jar" }).click();
  assert.ok(
    await externalDialog
      .getByRole("button", { name: "禁用 sodium.jar", exact: true })
      .isDisabled(),
  );
  await more("sodium.jar");
  assert.ok(
    await externalDialog
      .getByRole("button", { name: "删除 sodium.jar", exact: true })
      .isDisabled(),
  );
  await page.getByRole("link", { name: "开始游戏" }).click();
  await page.getByRole("link", { name: "游戏实例" }).click();
  await page.getByRole("button", { name: "版本池：手选根" }).waitFor();
  await more("外部版本");
  await page
    .getByRole("button", { name: "设置 外部版本", exact: true })
    .click();
  await fold("修复与高级管理");
  await externalDialog
    .getByRole("button", { name: "补全文件", exact: true })
    .click();
  await externalDialog
    .getByRole("alert")
    .filter({ hasText: "缺少待补全的父版本文件" })
    .waitFor();
  await externalDialog
    .getByRole("button", { name: "游戏实例", exact: true })
    .click();
  await page.getByRole("button", { name: "版本池：手选根" }).waitFor();
  await more("外部版本");
  assert.equal(await page.getByRole("button", { name: /设为首页/ }).count(), 0);
  await page
    .getByRole("button", { name: "删除 外部版本", exact: true })
    .click();
  const deletion = page.getByRole("dialog", { name: "删除本机版本" });
  await deletion
    .getByText("test/手选根/versions/same", { exact: true })
    .waitFor();
  assert.equal(
    await page.evaluate(
      () =>
        window.calls.filter(({ command }) => command === "delete_local_version")
          .length,
    ),
    0,
  );
  await deletion.getByRole("button", { name: "确认删除此版本" }).click();
  await deletion.waitFor({ state: "hidden" });
  await page
    .getByRole("button", { name: "版本池：手选根" })
    .waitFor({ state: "hidden" });
  await library.getByRole("button", { name: "版本池：全部实例" }).waitFor();
  await page.getByRole("button", { name: /林间小屋.*1\.20\.1/ }).waitFor();
  if (process.env.VERSION_SCREENSHOT_DIR)
    await page.screenshot({
      animations: "disabled",
      path: process.env.VERSION_SCREENSHOT_DIR + "/version-library.png",
    });

  const vanillaRow = library
    .locator(".version-row")
    .filter({ hasText: "原版存档" });
  const coverEditor = page.getByRole("region", { name: "版本设置", exact: true });
  const icon = coverEditor
    .locator("select")
    .filter({ has: page.locator('option[value="custom"]') });
  async function decodeCover(container, path) {
    const query = new URLSearchParams({ path }).toString();
    const image = container.locator('img.version-cover[src*="?' + query + '"]');
    await image.waitFor();
    await image.evaluate((element) => element.decode());
  }
  await decodeCover(vanillaRow, automaticCover);
  for (const [mode, expectedCover] of [
    ["custom", customCover],
    ["auto", automaticCover],
  ]) {
  await more("原版存档");
    await vanillaRow.getByRole("button", { name: "设置 原版存档" }).click();
  await fold("个性化");
    await icon.selectOption(mode);
    await decodeCover(coverEditor.locator(".version-summary"), expectedCover);
    await coverEditor.getByRole("button", { name: "游戏实例", exact: true }).click();
    await decodeCover(vanillaRow, expectedCover);
  }

  await page.evaluate(() => { window.failVersionSettings = true; });
  await more("林间小屋");
  await page.getByRole("button", { name: "设置 林间小屋" }).click();
  const dialog = page.getByRole("region", { name: "版本设置", exact: true });
  await dialog.getByRole("tab", { name: "概览", selected: true }).waitFor();
  assert.equal(await dialog.getByRole("tab").count(), 4);
  await dialog.getByText("受控版本设置读取失败", { exact: true }).waitFor();
  await dialog.getByRole("tab", { name: "设置", exact: true }).click();
  await page.evaluate(() => { window.failVersionSettings = false; });
  await dialog.getByRole("button", { name: "重新读取版本设置" }).click({ timeout: 2500 });
  await dialog.locator(".default-policy-group > summary").filter({hasText:"游戏窗口"}).click();
  await dialog.getByLabel("游戏窗口标题").fill("林间小屋游戏窗口");
  await dialog.locator(".default-policy-group > summary").filter({hasText:"游戏 Java"}).click();
  await dialog.getByLabel("Java 选择方式").selectOption("path");
  await dialog.getByRole("button", { name: "浏览：游戏 Java" }).click();
  assert.equal(
    await dialog.getByLabel("游戏 Java", { exact: true }).inputValue(),
    "test/chosen-java.exe",
  );
  await dialog.getByLabel("游戏 Java", { exact: true }).fill("");
  await dialog.getByRole("radio", { name: "自定义" }).check();
  const memory = dialog.getByRole("spinbutton", { name: "自定义内存（MiB）" });
  const slider = dialog.getByRole("slider", { name: "调节自定义内存（MiB）" });
  await memory.fill("4739");
  assert.equal(await memory.inputValue(), "4739");
  await slider.press("ArrowRight");
  assert.equal(await slider.inputValue(), await memory.inputValue());
  await memory.fill("4739");
  await dialog.getByRole("button", { name: "保存设置" }).click();
  await dialog.getByText("已保存。", { exact: true }).waitFor();
  assert.ok(
    await page.evaluate(() =>
      window.calls.some(
        ({ command, args }) =>
          command === "set_version_settings" &&
          args.request.settings.memory?.fixed.megabytes === 4739,
      ),
    ),
  );
  await dialog.getByRole("radio", { name: "自动配置" }).check();
  await dialog.getByText("游戏分配 8 GiB", { exact: true }).waitFor();
  if (process.env.VERSION_SCREENSHOT_DIR) {
    await page.locator(".main-content").evaluate((main) => main.scrollTo(0, 0));
    await page.screenshot({
      animations: "disabled",
      path: process.env.VERSION_SCREENSHOT_DIR + "/version-settings.png",
    });
  }
  await dialog.getByLabel("版本登录方式").selectOption("online");
  await dialog.getByLabel("版本正版账号").selectOption("known-account");
  await dialog.getByRole("button", { name: "保存设置" }).click();
  await dialog.getByText("已保存。", { exact: true }).waitFor();
  await dialog.getByRole("tab", { name: "导出" }).click();
  await dialog.getByRole("button", { name: "开始导出" }).click();
  await page.waitForFunction(() => !!window.finishExport);
  await dialog.getByRole("tab", { name: "概览" }).click();
  await dialog.getByRole("tab", { name: "导出" }).click();
  assert.equal(await dialog.getByRole("button", {name:"正在导出…"}).isDisabled(), true);
  await page.evaluate(() => window.finishExport());
  await dialog.getByText("test/generated.zip", { exact: true }).waitFor();
  await dialog.getByRole("tab", { name: "概览" }).click();
  await fold("游戏内版本信息");
  await dialog.getByLabel("自定义信息").fill("玩家实测版本");
  await dialog.getByRole("button", { name: "保存启动选项" }).click();
  await dialog.getByText("已保存。", { exact: true }).waitFor();
  const openMoments = dialog.getByRole("button", { name: /^游戏时刻/ });
  await openMoments.click();
  const album = page.getByRole("dialog", { name: /游戏时刻/ });
  await album.getByRole("textbox").fill("第一条铁路通车");
  await album.getByRole("button", { name: "保存时刻" }).click();
  await album.getByText("第一条铁路通车", { exact: true }).waitFor();
  await page.keyboard.press("Escape");
  await openMoments.click();
  await album.getByText("第一条铁路通车", { exact: true }).waitFor();
  await page.keyboard.press("Escape");
  await dialog.getByRole("button", { name: "写张便签" }).click();
  const note = page.getByRole("dialog", {name:"游戏便签"});
  await note.getByRole("textbox").fill("下次接着修车站");
  await note.getByRole("button",{name:"保存",exact:true}).click();
  await dialog.getByText("下次接着修车站",{exact:true}).waitFor();
  await dialog.getByRole("button",{name:"编辑便签"}).click();
  await note.getByRole("textbox").fill("");
  await note.getByRole("button",{name:"保存",exact:true}).click();
  await dialog.getByRole("button",{name:"写张便签"}).waitFor();
  await fold("个性化");
  await dialog.getByRole("button", { name: "修改版本名" }).click();
  const rename = page.getByRole("dialog", { name: "修改版本名" });
  await rename.getByLabel("显示名称").fill("收藏显示名");
  await rename.getByRole("button", { name: "保存", exact: true }).click();
  await page
    .getByRole("heading", { name: "收藏显示名", exact: true })
    .waitFor();
  if (process.env.VERSION_SCREENSHOT_DIR) {
    await page.locator(".main-content").evaluate((main) => main.scrollTo(0, 0));
    await page.screenshot({
      animations: "disabled",
      path: process.env.VERSION_SCREENSHOT_DIR + "/version-overview.png",
    });
  }

  await dialog.getByRole("tab", { name: "Mod 管理" }).click();
  await dialog.getByRole("button", { name: "禁用 (1)", exact: true }).click();
  const disabledName = dialog.getByText("lithium.jar", { exact: true });
  assert.equal(
    await disabledName.evaluate(
      (el) => getComputedStyle(el).textDecorationLine,
    ),
    "none",
  );
  assert.equal(await dialog.getByText("cloud.zip", { exact: true }).count(), 0);
  await dialog.getByRole("button", { name: "全选" }).click();
  assert.equal(
    await dialog
      .getByRole("checkbox", { name: "选择 lithium.jar" })
      .isChecked(),
    true,
  );
  if (process.env.VERSION_SCREENSHOT_DIR)
    await page.screenshot({
      animations: "disabled",
      path: process.env.VERSION_SCREENSHOT_DIR + "/version-mods.png",
    });

  await more("lithium.jar");
  await dialog.getByRole("button", { name: "详情 lithium.jar" }).click();
  await dialog.getByText("包含的 Mod：inactive、inactive-nested").waitFor();
  await more("lithium.jar");
  await dialog
    .getByRole("button", { name: "打开文件位置 lithium.jar" })
    .click();
  await dialog
    .getByRole("button", { name: "启用 lithium.jar", exact: true })
    .click();
  await dialog.getByRole("button", { name: "启用 (2)", exact: true }).click();
  await more("lithium.jar");
  await dialog
    .getByRole("button", { name: "删除 lithium.jar", exact: true })
    .click();
  await page
    .getByRole("dialog", { name: "删除 Mod" })
    .getByRole("button", { name: "确认删除", exact: true })
    .click();
  await dialog.getByRole("button", { name: "启用 (1)", exact: true }).waitFor();
  async function setUpdatesPolicy(value) {
    await dialog.getByRole("tab", { name: "设置" }).click();
    await dialog.getByText("高级选项", { exact: true }).click();
    await dialog
      .getByRole("checkbox", { name: "禁止更新 Mod" })
      .setChecked(value === "true");
    await dialog.getByRole("button", { name: "保存设置" }).click();
    await dialog.getByText("已保存。", { exact: true }).waitFor();
    await dialog.getByRole("tab", { name: "Mod 管理" }).click();
  }
  await setUpdatesPolicy("true");
  await dialog.getByText("此版本的设置已禁止检查和应用 Mod 更新。").waitFor();
  assert.ok(
    await dialog.getByRole("button", { name: "检查兼容更新" }).isDisabled(),
  );
  await setUpdatesPolicy("false");
  await dialog.getByRole("button", { name: "检查兼容更新" }).click();
  await dialog.getByRole("button", { name: "可更新 (1)", exact: true }).click();
  await dialog.getByRole("button", { name: "有兼容更新" }).click();
  const updateReview = page.getByRole("dialog", {
    name: "兼容更新 · sodium.jar",
  });
  await updateReview.getByText("候选版本 1.1 · sodium-next.jar").waitFor();
  await updateReview.getByText("来源尚未提供可验证的 SHA-1。").waitFor();
  assert.ok(
    await updateReview.getByRole("button", { name: "确认更新" }).isDisabled(),
  );
  await updateReview.getByRole("button", { name: "返回 Mod 列表" }).click();
  await more("sodium.jar");
  await dialog.getByRole("button", { name: "详情 sodium.jar" }).click();
  await dialog.getByText("兼容候选 1.1 · sodium-next.jar").waitFor();
  await dialog.getByRole("button", { name: "检查兼容更新" }).click();
  await dialog.getByRole("button", { name: "有兼容更新" }).click();
  await updateReview.getByRole("button", { name: "确认更新" }).click();
  await updateReview.waitFor({ state: "hidden" });
  await page.getByText("现有 JAR 正被占用", { exact: true }).waitFor();
  await dialog.getByRole("button", { name: "有兼容更新" }).click();
  await updateReview.getByRole("button", { name: "确认更新" }).click();
  await updateReview.waitFor({ state: "hidden" });
  await dialog
    .getByRole("status")
    .filter({ hasText: "已更新 sodium.jar · 1.1" })
    .waitFor();
  const install = dialog.getByRole("button", { name: "从文件安装" });
  await install.click();
  assert.equal(
    await page.evaluate(
      () =>
        window.calls.filter(({ command }) => command === "install_local_mod")
          .length,
    ),
    0,
  );
  await install.click();
  await dialog.getByRole("button", { name: "全部 (2)", exact: true }).click();
  await dialog.getByText("new.jar", { exact: true }).waitFor();
  await dialog.getByRole("button", { name: "下载新 Mod" }).click();
  await page.waitForFunction(
    () => location.hash === "#download?category=mod&instance=fabric",
  );
  const calls = await page.evaluate(() => window.calls);
  const applyRequests = calls
    .filter(
      ({ command, args }) =>
        command === "start_download" && args.recipe.kind === "mod_update",
    )
    .map(({ args }) => args.recipe.request);
  assert.equal(applyRequests.length, 2);
  assert.deepEqual(applyRequests[0], {
    instance_id: "fabric",
    row_id: "active",
    source_id: "modrinth-v2",
    project_id: "source-project",
    version_id: "release-next",
    file_id: "file-next",
    file_name: "sodium-next.jar",
    expected_sha1: "a".repeat(40),
  });
  assert.deepEqual(applyRequests[1], applyRequests[0]);
  assert.deepEqual(
    calls.find(({ command }) => command === "export_version_launch_script")
      .args,
    { request: { instance_id: "external", target_path: "test/chosen.cmd" } },
  );
  assert.ok(coverRequests.some((url) => url.pathname === "/external" &&
    url.searchParams.get("path") === "test/手选根/versions/same/.ylmcl/cover.png"));
  assert.equal(calls.filter(({ command }) => command === "read_version_cover").length, 0);
  assert.deepEqual(
    calls
      .filter(({ command }) => command === "set_version_cover")
      .map(({ args }) => args),
    [
      { instanceId: "vanilla", path: chosenCover },
      { instanceId: "vanilla", path: null },
    ],
  );
  assert.deepEqual(
    calls
      .filter(({ command }) => command === "open_version_directory")
      .map(({ args }) => args),
    [
      { instanceId: "external", directory: "version" },
      { instanceId: "external", directory: "saves" },
      { instanceId: "external", directory: "mods" },
    ],
  );
  assert.deepEqual(
    calls.find(({ command }) => command === "start_instance_install").args,
    { instanceId: "external", installerJava: null, installerSha1: null },
  );
  assert.deepEqual(
    calls.find(({ command }) => command === "delete_local_version").args,
    {
      request: {
        instance_id: "external",
        confirmed_path: "test/手选根/versions/same",
      },
    },
  );
  assert.deepEqual(
    calls.find(({ command }) => command === "reveal_local_mod").args,
    { instanceId: "fabric", rowId: "inactive" },
  );
  assert.equal(
    calls.filter(({ command }) => command === "version_scan_bootstrap").length,
    1,
  );
  const { attemptId, ...launchArgs } = calls.find(({ command }) => command === "launch_instance").args;
  assert.match(attemptId, /^[a-f0-9-]{36}$/);
  assert.deepEqual(launchArgs, { instanceId: "external", closeAfterWindow: true, onProgress: "__CHANNEL__:1" });
  assert.deepEqual(
    calls
      .filter(({ command }) => command === "start_version_scan")
      .map(({ args }) => args),
    [
      { request: { include_fixed_volumes: false } },
      { request: { include_fixed_volumes: false } },
      { request: { include_fixed_volumes: true } },
    ],
  );
  assert.deepEqual(
    calls.find(({ command }) => command === "cancel_version_scan").args,
    { request: { scan_id: "scan-1" } },
  );
  assert.deepEqual(
    calls.find(({ command }) => command === "add_version_root").args,
    { request: { path: "test/手选根" } },
  );
  assert.deepEqual(
    calls.find(
      ({ command, args }) =>
        command === "set_version_settings" &&
        args.request.settings.memory === "auto",
    ).args,
    {
      request: {
        instance_id: "fabric",
        settings: {
          memory: "auto",
          disable_mod_updates: false,
          window_title: "林间小屋游戏窗口",
          login: { online: { account_id: "known-account" } },
        },
      },
    },
  );
  assert.deepEqual(
    calls.filter(({ command }) => command === "set_version_settings").at(-1)
      .args,
    {
      request: {
        instance_id: "fabric",
        settings: {
          display_name: "收藏显示名",
          login: { online: { account_id: "known-account" } },
          memory: "auto",
          window_title: "林间小屋游戏窗口",
          custom_info: "玩家实测版本",
        },
      },
    },
  );
  assert.deepEqual(
    calls.find(({ command }) => command === "export_version_zip").args,
    { request: { instance_id: "fabric", target_path: "test/chosen.zip" } },
  );
  assert.deepEqual(
    calls.find(({ command }) => command === "install_local_mod").args,
    { request: { instance_id: "fabric", path: "test/new.jar" } },
  );
  assert.deepEqual(
    calls.find(({ command }) => command === "remove_local_mod").args,
    { request: { instance_id: "fabric", row_id: "inactive" } },
  );
  await page.getByRole("link", { name: "设置", exact: true }).click();
  await page.getByRole("button", { name: "浅色", exact: true }).click();
  await page.getByRole("button", { name: "樱花林", exact: true }).click();
  assert.equal(await page.locator("html").getAttribute("data-theme"), "light");
  assert.equal(await page.locator("html").getAttribute("data-biome"), "cherry");

  const settingSections = page.getByRole("navigation", { name: "设置分组" });
  await settingSections
    .getByRole("link", { name: "下载", exact: true })
    .click();
  await page.getByLabel("下载并发", { exact: true }).selectOption("fixed");
  const concurrency = page.getByRole("spinbutton", {
    name: "固定并发数",
    exact: true,
  });
  await concurrency.fill("37");
  await settingSections
    .getByRole("link", { name: "外观", exact: true })
    .click();
  await page.getByRole("group", { name: "生物群系配色" }).waitFor();
  await settingSections
    .getByRole("link", { name: "下载", exact: true })
    .click();
  assert.equal(await concurrency.inputValue(), "37");
  await page.getByLabel("任务总限速", { exact: true }).selectOption("limited");
  await page
    .getByRole("combobox", { name: "常用限速", exact: true })
    .selectOption(String(20 * 1048576));
  await page.getByRole("button", { name: "浏览：独立安装目标目录" }).click();
  await page.getByRole("button", { name: "保存偏好" }).click();
  await page.getByText("下载设置已保存。", { exact: true }).waitFor();
  assert.deepEqual(
    await page.evaluate(
      () =>
        window.calls.find(({ command }) => command === "set_launcher_settings")
          .args.request.settings.download,
    ),
    {
      concurrency: { fixed: { level: 37 } },
      speed_limit: { bytes_per_second: { bytes_per_second: 20 * 1048576 } },
      target_dir: "test/手选根",
    },
  );
  await settingSections
    .getByRole("link", { name: "外观", exact: true })
    .click();
  await page.getByLabel("减少动态效果").check();
  await page.getByRole("link", { name: "游戏实例", exact: true }).click();
  await library.waitFor();
  assert.equal(
    await page
      .locator(".version-library")
      .evaluate((el) => getComputedStyle(el.parentElement).animationName),
    "none",
  );
  assert.equal(
    await page
      .locator(".version-library")
      .evaluate(
        (el) =>
          getComputedStyle(
            el.querySelector(".version-panel"),
            "::details-content",
          ).transitionDuration,
      ),
    "0s",
  );
  await page.reload();
  await library.waitFor();
  assert.equal(await page.locator("html").getAttribute("data-theme"), "light");
  assert.equal(await page.locator("html").getAttribute("data-biome"), "cherry");
  assert.equal(
    await page.locator("html").getAttribute("data-reduce-motion"),
    "true",
  );
  await page.keyboard.press("Control+k");
  const quickSearch = page.getByRole("combobox", { name: "搜索页面或操作" });
  await quickSearch.waitFor();
  await quickSearch.fill("日志");
  await quickSearch.press("Enter");
  await page
    .getByRole("heading", { name: "运行与诊断", exact: true })
    .waitFor();
  await page.getByRole("button", { name: "读取最近日志" }).click();
  await page.getByLabel("最近会话日志尾部（最多 32 KiB）").waitFor();
  const originalGame = await page.locator(".native-diagnostics-toolbar select").inputValue();
  const oldLogCalls = await page.evaluate(() => window.calls.filter((c) => c.command === "instance_log_tail").length);
  await page.getByRole("link", { name: "开始游戏", exact: true }).click();
  const start = page.locator(".native-runtime-compact [data-action=launch]");
  async function sessionStatus(status, label) {
    await page.evaluate((value) => {
      window.sessionStatus = value;
      if (value === "live") window.dispatchEvent(new Event("focus"));
    }, status);
    await start.and(page.getByRole("button", { name: label, exact: true })).waitFor();
  }
  await sessionStatus("live", "游戏正在运行");
  assert.equal(await start.isDisabled(), true);
  await sessionStatus("unavailable", "进程状态未确认");
  assert.equal(await start.isDisabled(), true);
  // No navigation, focus event or manual refresh after the transient failure.
  await sessionStatus("stale-receipt", "启动游戏");
  assert.equal(await start.isEnabled(), true);
  await page.evaluate(() => { delete window.sessionStatus; });
  await page.evaluate(() => { window.diskFull = true; });
  await page.locator(".native-runtime-compact [data-action=launch]").click();
  await page.getByRole("button", { name: "查看运行与诊断" }).click();
  const record = page.locator(".runtime-record");
  await record.getByText("磁盘空间不足。请释放一些空间后重试。").waitFor();
  await record.getByText(/本次没有游戏日志/).waitFor();
  assert.equal(await page.evaluate(() => window.calls.filter((c) => c.command === "instance_log_tail").length), oldLogCalls);
  assert.ok(new URLSearchParams(new URL(page.url()).hash.split("?")[1]).get("attempt"));
  await record.getByRole("button", { name: "准备求助摘要" }).click();
  await page.getByRole("textbox", { name: /可以删改/ }).fill("自选求助内容");
  await page.getByRole("button", { name: "关闭", exact: true }).last().click();
  const failedRoute=new URL(page.url()).hash;
  assert.equal(await record.getByRole("button", { name: /检查.*命令|调整此实例的启动设置/ }).count(), 0);
  await record.getByRole("button", { name: "打开实例目录" }).waitFor();
  await page.locator(".diagnostic-target > summary").click();
  await page.locator(".native-diagnostics-toolbar").getByRole("button", { name: "版本设置" }).click();
  await dialog.locator(".default-policy-group > summary").filter({hasText:"游戏窗口"}).click();
  await dialog.getByLabel("游戏窗口标题").fill("重试时使用这个标题");
  await page.evaluate(()=>{window.refuseRepairSave=true});
  await dialog.getByRole("button",{name:"保存并返回诊断"}).click();
  await dialog.getByText("受控保存失败",{exact:true}).waitFor();
  assert.equal(await dialog.getByLabel("游戏窗口标题").inputValue(),"重试时使用这个标题");
  await page.evaluate(()=>{window.refuseRepairSave=false});
  await dialog.getByRole("button",{name:"保存并返回诊断"}).click();
  await record.getByText(/磁盘空间不足/).waitFor();assert.equal(new URL(page.url()).hash,failedRoute);
  await page.locator(".native-diagnostics [data-action=launch]").click();
  await page.waitForFunction(old=>location.hash!==old,failedRoute);
  const retried=new URLSearchParams(new URL(page.url()).hash.split("?")[1]);
  assert.equal(retried.get("instance"),originalGame);
  assert.notEqual(retried.get("attempt"),new URLSearchParams(failedRoute.split("?")[1]).get("attempt"));
  await record.getByText(/磁盘空间不足/).waitFor();
  await page.evaluate(() => { location.hash = "tools?instance=missing-game"; });
  await page.getByText(/原来选择的游戏实例已不在库中/).waitFor();
  assert.equal(await page.locator(".native-diagnostics [data-action=launch]").count(), 0);
  await page.locator(".native-diagnostics select").selectOption(originalGame);
  await page.locator(".native-diagnostics-toolbar select").waitFor();
  if (process.env.VERSION_SCREENSHOT_DIR) {
    await page.screenshot({
      path: process.env.VERSION_SCREENSHOT_DIR + "/diagnostics-dark.png",
    });
  }
  await page.getByRole("link", { name: "游戏实例", exact: true }).click();
  const librarySearch = page.getByRole("textbox", { name: "查找版本" });
  await librarySearch.waitFor();
  await page.keyboard.press("/");
  assert.ok(
    await librarySearch.evaluate((input) => input === document.activeElement),
  );
  if (process.env.VERSION_SCREENSHOT_DIR) {
    const screenshot = (name) =>
      page.screenshot({
        path: process.env.VERSION_SCREENSHOT_DIR + "/" + name + ".png",
      });
    await page.getByRole("link", { name: "设置", exact: true }).click();
    await page.getByRole("button", { name: "深色", exact: true }).click();
    await page.getByRole("button", { name: "森林", exact: true }).click();
    await screenshot("settings-dark");
    await page.keyboard.press("Control+k");
    await quickSearch.waitFor();
    await screenshot("quick-navigate-dark");
    await page.keyboard.press("Escape");
    await quickSearch.waitFor({ state: "hidden" });
    await page.keyboard.press("Control+k");
    await quickSearch.fill("账号");
    await quickSearch.press("Enter");
    const accounts = page.getByRole("dialog", { name: "账号管理" });
    await accounts.waitFor();
    await accounts.getByRole("heading", { name: "默认启动身份" }).waitFor();
    await screenshot("accounts-dark");
    await page.keyboard.press("Escape");
    await accounts.waitFor({ state: "hidden" });
    await page.getByRole("link", { name: "开始游戏" }).click();
    await page
      .getByRole("heading", { name: "开始游戏", exact: true })
      .waitFor();
    await screenshot("home-dark");
    await page.getByRole("link", { name: "游戏实例", exact: true }).click();
    await library.waitFor();
    for (const [width, height] of [
      [1440, 900],
      [900, 620],
      [390, 780],
    ]) {
      await page.setViewportSize({ width, height });
      await page.waitForFunction(() =>
        document.querySelector(".version-group"),
      );
      const bounds = await page
        .locator(".main-content")
        .evaluate((main) => [main.clientWidth, main.scrollWidth]);
      assert.ok(
        bounds[1] <= bounds[0],
        "Unexpected horizontal overflow at " + width,
      );
      await screenshot("library-dark-" + width);
      if (width === 1440) {
        await picker.click();
        await options.waitFor();
        await screenshot("pool-picker-dark");
        await library
          .getByRole("heading", { name: "游戏实例", exact: true })
          .hover();
      }
    }
  }
  console.log(
    "Version discovery, overrides, local Mod operations, compatible updates, ZIP and download target passed.",
  );
  await page.evaluate(() => {
    window.largeModFixture = true;
    location.hash = "instances?version=fabric&tab=mods";
  });
  const list = page.locator(".version-mods");
  await list.locator("li").first().waitFor();
  const count = await list.locator("li").count();
  assert.ok(count > 0 && count < 100, "10,000 mods must use a bounded viewport");
  await list.evaluate(node => { node.parentElement.scrollTop = node.parentElement.scrollHeight; });
  await list.getByText("mod-9999.jar", {exact:true}).first().waitFor();
  console.log("10,000 mods mounted", count, "initial rows; last mod reachable");
  await page.evaluate(()=>{location.hash="instances?version=orphan&tab=overview";});
  await fold("修复与高级管理");
  await page.getByRole("button",{name:"版本来源与更新",exact:true}).click();
  const origin=page.getByRole("dialog",{name:/的版本来源/});
  await origin.getByText(/已装发行文件 original-file/).waitFor();
  await origin.getByRole("button",{name:"选择本地候选包"}).click();
  await origin.getByRole("heading",{name:"有 1 项修改冲突，只能独立试装"}).waitFor();
  assert.equal(await origin.getByRole("checkbox",{name:/保留本机 Mod/}).count(),0);
  assert.equal(await origin.locator("pre").count(),0,"large difference text is deferred until opened");
  await origin.getByText(/旧版、本机与候选的内容差异/).click();
  await origin.locator("pre").filter({hasText:"双方修改有冲突"}).waitFor();
  for(const width of [1200,390]){
    await page.setViewportSize({width,height:820});
    await origin.locator(".pack-verdict").scrollIntoViewIfNeeded();
    assert.equal(await origin.evaluate(el=>el.scrollWidth<=el.clientWidth+1),true);
    if(process.env.YLMCL_VISUAL_EVIDENCE) await page.screenshot({path:path.join(process.env.YLMCL_VISUAL_EVIDENCE,"pack-conflict-"+width+".png"),animations:"disabled"});
  }
  await page.setViewportSize({width:1200,height:840});
  await origin.getByRole("button",{name:"选择本地候选包"}).click();
  await origin.getByRole("heading",{name:"可在新实例中保留本机改动"}).waitFor();
  assert.ok(await origin.getByRole("checkbox",{name:/保留本机 Mod/}).isChecked());
  await origin.getByRole("button",{name:"从这个原发行文件重建独立副本"}).click();
  await page.waitForFunction(()=>Boolean(window.originalPackSubmission));
  const submitted=await page.evaluate(()=>window.originalPackSubmission);
  assert.deepEqual([submitted.source,submitted.project_id,submitted.file_id,submitted.expected_sha1],
    ["modrinth-v2","known-project","original-file","a".repeat(40)]);

  await verifyModJourney(page);
  await verifyLaunchDefaults(page);
  await verifyWorkbench(page);
  await page.goto(process.env.FRONTEND_URL+"?many-instances#instances");
  const pane=page.locator(".main-content");
  const rows=pane.locator(".version-row");
  await rows.first().waitFor();
  const mounted=await rows.count();
  assert.ok(mounted>0 && mounted<80,"large version groups only mount the window");
  console.log("300 versions mounted",mounted,"initial rows");
  await pane.evaluate(el=>el.scrollTop=el.scrollHeight);
  const last=rows.filter({hasText:"实例 299"});
  await last.waitFor();
  const virtualHeight=()=>pane.locator(".version-group [data-index]").first().evaluate(row=>parseFloat(row.parentElement.style.height));
  const heightBefore=await virtualHeight();
  await last.locator(".version-row-select").click();
  await page.getByRole("tablist",{name:"版本设置栏目"}).waitFor();
  await page.evaluate(async()=>{for(let i=0;i<4;i++) await new Promise(done=>requestAnimationFrame(done));});
  assert.ok(Math.abs(await virtualHeight()-heightBefore)<150,"hidden rows must not collapse the estimated library height");
  await page.goBack();
  await last.waitFor();
  await page.waitForFunction(()=>{const main=document.querySelector(".main-content"),row=main?.querySelector('[data-index="299"]');if(!row)return false;const a=main.getBoundingClientRect(),b=row.getBoundingClientRect();return a.top<b.bottom && b.top<a.bottom;});
  assert.ok(await pane.evaluate(el=>el.scrollTop> el.clientHeight),"return restores library scroll");
  await pane.evaluate(el=>el.scrollTop=0);
  const first=rows.filter({hasText:"实例 000"});
  await first.locator(".version-row-select").focus();
  await pane.evaluate(el=>el.scrollTop=el.scrollHeight);
  assert.equal(await first.locator(".version-row-select").evaluate(el=>document.activeElement===el),true,"scrolling keeps the focused row mounted");
  await pane.getByRole("textbox",{name:"查找版本"}).focus();
  await pane.getByRole("textbox",{name:"查找版本"}).fill("实例 120");
  await page.waitForFunction(()=>document.querySelectorAll(".version-row").length===1);
  await rows.filter({hasText:"实例 120"}).locator(".version-row-select").focus();
  assert.equal(await rows.locator(".version-row-select").evaluate(el=>document.activeElement===el),true);
} catch (error) {
  await recordFailure(browser);
  throw error;
} finally {
  await browser.close();
}
