import {casePage,recordFailure} from "./caseTrace.mjs";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { buildSuiteAssets } from "../../scripts/server-suite-assets.mjs";
const { chromium } = createRequire(import.meta.url)(
  process.env.PLAYWRIGHT_MODULE || "playwright",
);
const browser = await chromium.launch({
  executablePath: process.env.BROWSER_EXECUTABLE,
  headless: true,
});
try {
  const page = await casePage(browser, { viewport: { width: 930, height: 740 } });
  const assets = await buildSuiteAssets();
  await page.route("http://suiteasset.localhost/**", (r) => {
    const name = new URL(r.request().url()).pathname.slice(1);
    return r.fulfill({
      status: assets[name] ? 200 : 404,
      contentType:
        {
          "index.html": "text/html; charset=utf-8",
          "console.js": "application/javascript",
          "console.css": "text/css",
        }[name] ?? "text/plain",
      body: assets[name] ?? "",
    });
  });
  await page.addInitScript(() => {
    if (window !== top) return;
    localStorage.setItem("ylmcl.lastWorkspace", "server");
    let rows = [],
      phase = "downloading",
      task = 0;
    const active = () =>
      window.working
        ? [
            {
              key: "k",
              task,
              name: "probe.jar",
              phase,
              downloaded: 120,
              total: 800,
            },
          ]
        : [];
    const hit = {
      project_id: "target",
      title: "目录工具",
      source_id: "modrinth-v2",
      summary: "展示已核对的发行文件",
      game_versions: ["1.20.1"],
    };
    window.calls = [];
    window.__TAURI_INTERNALS__ = {
      transformCallback: () => 1,
      invoke: async (command, args) => {
        if (command === "suite_info") return { installed: true };
        if (command === "list_versions")
          return { versions: ["1.20.10","1.20.1", ...Array.from({length:16},(_,i) => "1.16." + i)].map(id => ({id,kind:"release",released:"2024-08-08T12:00:00Z"})) };
        if (command === "suite_pack_files") {
          window.packReleaseRequest=args.request;
          return {files:[],page:{...args.request.page,has_more:false}};
        }
        if (command === "suite_pack_search")
          return {
            items: Array.from({ length: args.request.page.limit }, (_, i) => ({
              ...hit,
              source_id: args.request.source, project_id: "pack" + i,
              title: args.request.source + " 整合包 " + i,
            })),
            page: { ...args.request.page, has_more: false },
          };
        const req = args?.request;
        if (command !== "suite_request" || !req) throw Error(command);
        window.calls.push(req);
        switch (req.op) {
          case "creationStart":
            window.buildTask = {
              id: req.input.requestId,
              attempt: 1,
              phase: "core",
              status: "running",
              input: req.input,
              bytes: [4096, 9000],
            };
            return window.buildTask;
          case "creationList":
            return window.buildTask
              ? [
                  {
                    ...window.buildTask,
                    actions: {
                      paused: ["resume", "stop"],
                      running:
                        window.buildTask.phase === "core"
                          ? ["pause", "stop"]
                          : ["stop"],
                      stopped: ["retry"],
                      done: [],
                    }[window.buildTask.status],
                  },
                ]
              : [];
          case "creationControl": {
            const task = window.buildTask;
            if (req.job !== task.id || req.attempt !== task.attempt)
              throw Error("任务已变化");
            task.status = {
              pause: "paused",
              resume: "running",
              stop: "stopped",
            }[req.action];
            return task;
          }
          case "creationRetry":
            window.buildTask = {
              ...window.buildTask,
              attempt: 2,
              status: "running",
              phase: "installer",
              bytes: null,
            };
            return window.buildTask;
          case "hello":
            return { protocol: 1 };
          case "list":
            return window.created
              ? [
                  {
                    id: "new",
                    kind: "Vanilla",
                    name: "新建测试服",
                    root: "fixture",
                  },
                ]
              : [];
          case "paperVersions":
            await new Promise((resolve) => {
              window.paperReply = resolve;
            });
            return ["1.20.1"];
          case "extensionSearch": {
            const q = req.query;
            if (q.search === "跨站同编号") {
              if(q.source === "curseforge-v1") await new Promise(r => setTimeout(r,75));
              return {items:[0,1].map(n=>({...hit,source_id:q.source,project_id:String(n),title:q.source+"/"+n})),page:{...q.page,has_more:false}};
            }
            if(q.search === "部分来源" && q.source === "curseforge-v1" && !window.retryMixed) throw Error("测试来源暂不可用");
            if (q.source === "curseforge-v1")
              return {items:[{...hit, source_id:q.source, project_id:"42", title:"CF 测试模组"}], page:{...q.page,has_more:false}};
            if (q.search === "连滚" || q.search === "连续翻阅") {
              const { offset, limit } = q.page;
              if (q.loader === "spigot") {
                await new Promise((resolve) => {
                  window.releaseFilter = resolve;
                });
                return {
                  page: { offset, limit, has_more: false },
                  items: [{ ...hit, project_id: "spigotOnly" }],
                };
              }
              if (q.loader !== "paper")
                return { items: [], page: { offset, limit, has_more: false } };
              if (
                q.search === "连续翻阅" &&
                offset === 12 &&
                !window.hadFeedFailure
              ) {
                window.hadFeedFailure = true;
                await new Promise((resolve) => {
                  window.releaseAppend = resolve;
                });
                throw Error("续载连接中断");
              }
              const items = Array.from({ length: limit }, (_, i) => {
                const id = offset === 12 && i === 0 ? 11 : offset + i;
                return {
                  ...hit,
                  project_id: "flow" + id,
                  title: "测试插件 " + id,
                };
              });
              return { items, page: { offset, limit, has_more: offset < 36 } };
            }
            if (q.search === "slow")
              await new Promise((r) => {
                window.finishSlow = r;
              });
            if (q.search === "fail") throw Error("本次来源不可达");
            const items =
              q.search === "none"
                ? []
                : [
                    {
                      ...hit,
                      title: q.search === "slow" ? "过期项目" : hit.title,
                    },
                  ];
            return {
              items,
              page: {
                offset: 0,
                limit: 12,
                total: items.length,
                has_more: false,
              },
            };
          }
          case "extensionFiles":
            if(req.query.source === "curseforge-v1") return {title:"CF 测试模组",files:[
              {source_id:req.query.source,project_id:"42",file_id:"101",file_name:"blocked.jar",loaders:req.query.loader === "paper" ? [] : ["fabric"],checksum:{algorithm:"sha1",value:"a".repeat(40)},availability:"source_restricted"},
              {source_id:req.query.source,project_id:"42",file_id:"102",file_name:req.query.loader === "datapack" ? "cf-world.zip" : "cf.jar",loaders:req.query.loader === "paper" ? [] : [req.query.loader],checksum:{algorithm:"sha1",value:"b".repeat(40)},availability:"compatibility_unknown"}
            ],page:{...req.query.page,has_more:false}};
            if (req.query.project_id.startsWith("flow")) {
              const { offset, limit } = req.query.page;
              return {
                title: hit.title,
                page: { offset, limit, has_more: offset < 16 },
                files: Array.from(
                  { length: offset === 16 ? 2 : limit },
                  (_, i) => ({
                    source_id: "modrinth-v2",
                    file_id: "v" + (offset + i),
                    project_id: req.query.project_id,
                    file_name: "flow-" + (offset + i) + ".jar",
                    loaders: ["paper"],
                    game_versions: ["1.20.1"],
                    checksum: { algorithm: "sha1", value: "b".repeat(40) },
                  }),
                ),
              };
            }
            return {
              title: hit.title,
              files: [
                {
                  file_id: "file1",
                  project_id: "target",
                  file_name: "probe.jar",
                  loaders: ["paper"],
                  game_versions: ["1.20.1"],
                  checksum: { algorithm: "sha1", value: "a".repeat(40) },
                },
              ],
              page: { ...req.query.page, has_more: false },
            };
          case "extensionAcquire": {
            if(req.choice.source==="curseforge-v1") return {cancelled:true};
            const item = {
              title: hit.title,
              key: "k",
              choice: req.choice,
              at: 10,
              available: true,
            };
            window.working = true;
            phase = "downloading";
            ++task;
            const canceled = await new Promise((resolve) => {
              window.finishTransfer = resolve;
            });
            window.working = false;
            if (canceled) return { cancelled: true };
            rows = [item];
            return item;
          }
          case "extensionControl":
            if (req.task !== task || !window.working) throw Error("过期任务");
            if (req.action === "cancel") {
              phase = "cancelling";
              window.finishTransfer(true);
            } else phase = req.action === "pause" ? "paused" : "downloading";
            return { active: active() };
          case "extensionActivity":
            return { active: active() };
          case "extensionLibrary":
            return { items: rows, issues: [], active: active() };
          case "extensionRemove":
            rows = [];
            return null;
          default:
            throw Error(req.op);
        }
      },
    };
  });
  await page.goto(process.env.FRONTEND_URL);
  const suite = page.frameLocator("iframe");
  await suite.getByRole("button", { name: "下载中心", exact: true }).click();
  const search = suite.getByRole("textbox", { name: "搜索服主资源" });
  const submit = async (text) => {
    await search.fill(text);
    await search.press("Enter");
  };
  const picker = suite.getByLabel("资源来源");
  assert.equal(await picker.inputValue(),"all");
  await suite.locator('[data-project="42"]').waitFor();
  await suite.locator('[data-project="target"]').waitFor();
  await submit("跨站同编号");
  const cards=suite.locator(".catalog-card");
  await cards.nth(3).waitFor();
  assert.deepEqual(await cards.locator(".catalog-card-copy > strong").allTextContents(),
    ["modrinth-v2/0","curseforge-v1/0","modrinth-v2/1","curseforge-v1/1"]);
  await submit("部分来源");
  await suite.locator('[data-project="target"]').waitFor();
  await suite.getByRole("alert").filter({hasText:"CurseForge"}).waitFor();
  await page.evaluate(()=>{window.retryMixed=true;});
  await suite.getByRole("button",{name:/重试.*CurseForge/}).click();
  await suite.locator('[data-project="42"]').click();
  await suite.getByText("cf.jar",{exact:true}).waitFor();
  await suite.getByRole("button",{name:"返回资源列表"}).click();
  assert.deepEqual(await page.evaluate(()=>window.calls.filter(c=>c.op==="extensionSearch" && c.query.search==="部分来源").map(c=>c.query.source)),
    ["modrinth-v2","curseforge-v1","curseforge-v1"]);
  await submit("");
  await suite.getByRole("button",{name:"数据包",exact:true}).click();
  await page.waitForFunction(() => ["modrinth-v2","curseforge-v1"].every(source=>window.calls.some(c=>c.op==="extensionSearch"&&c.query.source===source&&c.query.category==="data_pack")));
  const versionFilter = suite.getByRole("button",{name:/^Minecraft 版本筛选：/});
  for (const [kind, loader] of [["服务端插件","paper"],["服务端模组","fabric"],["数据包","datapack"]]) {
  await suite.getByRole("button",{name:kind,exact:true}).click();
  const arrow = versionFilter.locator(".disclosure-arrow");
  await arrow.evaluate(el=>Promise.all(el.getAnimations().map(a=>a.finished)));
  assert.equal(await arrow.evaluate(e=>getComputedStyle(e).getPropertyValue("--disclosure-tilt").trim()), "37deg");
  await versionFilter.click();
  await arrow.evaluate(el=>Promise.all(el.getAnimations().map(a=>a.finished)));
  assert.equal(await arrow.evaluate(e=>getComputedStyle(e).getPropertyValue("--disclosure-tilt").trim()), "-37deg");
  const lookup = suite.getByRole("searchbox",{name:"查找版本号"});
  const picker = suite.getByRole("dialog",{name:"Minecraft 版本筛选"});
  await picker.waitFor();
  assert.equal(await picker.evaluate(el => el.matches(":modal")),false);
  const panel = await picker.boundingBox(), anchor = await versionFilter.boundingBox();
  assert.ok(Math.min(Math.abs(panel.y-anchor.y-anchor.height),Math.abs(anchor.y-panel.y-panel.height)) < 12,"picker is anchored to the filter");
  await lookup.fill("1.20.1");
  await picker.getByText(/发布于 2024\/08\/08/).first().waitFor();
  await lookup.press("Enter");
  await suite.getByRole("button",{name:"Minecraft 版本筛选：1.20.1",exact:true}).waitFor();
  const source = suite.getByRole("combobox",{name:"资源来源",exact:true});
  await source.click();
  const choices = suite.locator(".choice-menu:popover-open");
  await choices.getByRole("option",{name:"CurseForge",exact:true}).waitFor();
  assert.equal(await source.getAttribute("aria-expanded"),"true");
  assert.equal(await source.evaluate(el=>el.matches(":open")),false,"no system picker");
  await source.press("Escape");
  assert.equal(await source.getAttribute("aria-expanded"),"false");
  await source.click();
  await choices.getByRole("option",{name:"CurseForge",exact:true}).click();
  await suite.locator('[data-project="42"]').click();
  assert.ok(await suite.locator("li").filter({hasText:"blocked.jar"}).getByRole("button",{name:"只下载"}).isDisabled());
  await suite.locator("li").filter({hasText:loader === "datapack" ? "cf-world.zip" : "cf.jar"}).getByRole("button",{name:"只下载"}).click();
  await page.waitForFunction(l=>window.calls.some(c=>c.op==="extensionAcquire"&&c.choice.source==="curseforge-v1"&&c.choice.file_id==="102"&&c.choice.game_version==="1.20.1"&&c.choice.loader===l),loader);
  await suite.getByRole("button",{name:"返回资源列表"}).click();
  await suite.getByLabel("资源来源").selectOption("modrinth-v2");
  await versionFilter.click();
  await suite.getByRole("button",{name:"全部 MC 版本",exact:true}).click();
  }
  await suite.getByRole("button",{name:"服务端插件",exact:true}).click();
  await verifyBrowsing({ page, suite, search, submit });
  await submit("slow");
  await page.waitForFunction(() => !!window.finishSlow);
  await submit("none");
  await suite.getByText(/当前条件没有匹配项目/).waitFor();
  await page.evaluate(() => window.finishSlow());
  assert.equal(await suite.getByText("过期项目").count(), 0);
  await submit("fail");
  await suite
    .getByRole("alert")
    .getByText("本次来源不可达", { exact: false })
    .waitFor();
  await submit("");
  await suite.locator('[data-project="target"]').click();
  await suite.getByRole("button", { name: "只下载", exact: true }).waitFor();
  assert.equal(
    await suite.getByRole("button", { name: "下载并准备安装" }).count(),
    0,
    "no server means no target writes",
  );
  await suite.getByRole("button", { name: "只下载", exact: true }).click();
  await page.waitForFunction(() => !!window.finishTransfer);
  await suite.getByRole("button", { name: "已下载", exact: true }).click();
  await suite.getByText("正在下载：probe.jar").waitFor();
  assert.equal(
    await suite.getByRole("progressbar").getAttribute("value"),
    "120",
  );
  assert.equal(await suite.getByRole("progressbar").getAttribute("max"), "800");
  await suite.getByRole("button", { name: "暂停下载" }).click();
  await suite.getByText("已暂停：probe.jar").waitFor();
  await suite.getByRole("button", { name: "发现资源" }).click();
  await suite.getByRole("button", { name: "继续下载" }).click();
  await suite.getByText("正在下载：probe.jar").waitFor();
  await suite.getByRole("button", { name: "取消下载" }).click();
  await suite.getByText(/已取消下载，没有新增/).waitFor();
  await suite.getByRole("button", { name: "只下载", exact: true }).click();
  await suite.getByRole("button", { name: "已下载", exact: true }).click();
  await suite.getByText("正在下载：probe.jar").waitFor();
  await page.evaluate(() => window.finishTransfer());
  await suite.getByText("probe.jar", { exact: true }).waitFor();
  await page.setViewportSize({ width: 390, height: 740 });
  assert.ok(
    await suite.locator("main").evaluate((e) => e.scrollWidth <= e.clientWidth),
  );
  assert.equal(
    await page.evaluate(() =>
      window.calls.some((r) => r.op === "extensionStage" || r.stage),
    ),
    false,
  );
  const remove = suite.getByRole("button", { name: "移除下载", exact: true });
  await remove.click();
  await suite.getByRole("button", { name: "保留文件" }).click();
  await suite.getByText("probe.jar", { exact: true }).waitFor();
  await remove.click();
  await suite.getByRole("button", { name: "确认移除下载" }).click();
  await suite.getByText(/还没有下载文件/).waitFor();
  assert.ok(await page.evaluate(() => {
    const removed = window.calls.findLastIndex((call) => call.op === "extensionRemove");
    return removed >= 0 && window.calls.slice(removed + 1).some((call) => call.op === "extensionLibrary");
  }), "removal invalidates the library even when its load callback is reused");
  await suite.getByRole("button", { name: "选择或接入服务器" }).click();
  await suite.getByRole("button", { name: /新建服务端/ }).click();
  await verifyCreateModes({ page, suite });
  await suite.getByRole("checkbox", { name: /EULA/ }).check();
  await suite.getByRole("button", { name: "下载并创建" }).click();
  await suite.getByRole("heading", { name: "建服任务" }).waitFor();
  await suite.getByRole("button", { name: "暂停下载" }).click();
  await suite.getByText("下载已暂停").waitFor();
  await suite.getByRole("button", { name: "资源下载", exact: true }).click();
  await suite.getByRole("button", { name: "建服任务", exact: true }).click();
  await suite.getByRole("button", { name: "继续下载" }).click();
  await suite.getByRole("button", { name: "暂停下载" }).waitFor();
  await suite.getByRole("button", { name: "停止创建" }).click();
  await suite.getByRole("button", { name: "继续创建" }).click();
  await suite.getByRole("button", { name: "当前步骤结束后停止" }).waitFor();
  assert.equal(
    await suite.getByRole("button", { name: "暂停下载" }).count(),
    0,
  );
  await suite.locator("#library").click();
  await suite.getByRole("button", { name: "查看建服任务" }).click();
  await page.evaluate(() => {
    window.created = true;
    window.buildTask.status = "done";
    window.buildTask.result = { id: "new", name: "新建测试服" };
  });
  await suite.getByRole("button", { name: "管理这台服务器" }).waitFor();
  await suite
    .locator("#server option[value=new]")
    .waitFor({ state: "attached" });
  assert.equal(await suite.locator("#server").inputValue(), "");
  assert.equal(
    await suite.locator("body").getAttribute("data-page"),
    "creationTasks",
  );
  assert.ok(
    await suite.locator("main").evaluate((e) => e.scrollWidth <= e.clientWidth),
  );
  console.log(
    "PASS real packaged catalog: search, empty vs failure, stale response, no-target download, local shelf and narrow fit",
  );
} catch (error) {
  await recordFailure(browser);
  throw error;
} finally {
  await browser.close();
}

async function verifyBrowsing({ page, suite, search, submit }) {
  const main = suite.locator("main");
  const loader = suite.getByRole("combobox", { name: "加载器" });
  const pos = () => main.evaluate((m) => m.scrollTop);
  const setTop = (top) =>
    main.evaluate((m, y) => {
      m.scrollTop = y;
    }, top);
  const frames = () =>
    main.evaluate(
      () =>
        new Promise((r) =>
          requestAnimationFrame(() => requestAnimationFrame(r)),
        ),
    );
  await page.setViewportSize({ width: 390, height: 620 });
  await submit("连滚");
  await suite.locator('[data-project="flow11"]').waitFor();
  assert.equal(
    await suite.getByRole("button", { name: "下一页", exact: true }).count(),
    0,
  );
  await setTop(165);
  await frames();
  await search.focus();
  const focus = await search.evaluate((e) => ({
    inside: getComputedStyle(e).outlineStyle,
    outside: getComputedStyle(e.parentElement).outlineStyle,
  }));
  assert.equal(focus.inside, "none");
  assert.equal(focus.outside, "solid");
  assert.ok(await main.evaluate((m) => m.scrollWidth <= m.clientWidth));
  const before = await pos();
  assert.ok(before > 60);
  await loader.selectOption("spigot");
  await page.waitForFunction(() => !!window.releaseFilter);
  await frames();
  assert.ok(
    Math.abs(before - (await pos())) <= 2,
    "select must stay in place during slow reads",
  );
  await page.evaluate(() => window.releaseFilter());
  await suite.locator('[data-project="spigotOnly"]').waitFor();
  assert.ok(
    Math.abs(before - (await pos())) <= 2,
    "short results must not pull filters away",
  );
  for (const kind of ["服务端模组", "数据包", "服务端插件"]) {
    const button = suite.getByRole("button", { name: kind, exact: true });
    await button.scrollIntoViewIfNeeded();
    const anchor = await button.evaluate((b) => {
      const m = b.closest("main");
      m.scrollTop +=
        b.getBoundingClientRect().top - m.getBoundingClientRect().top - 15;
      return [m.scrollTop, b.getBoundingClientRect().top];
    });
    await button.click();
    if (kind === "服务端插件")
      await suite.locator('[data-project="flow11"]').waitFor();
    else await suite.getByText(/当前条件没有匹配项目/).waitFor();
    const after = await button.evaluate((b) => [
      b.closest("main").scrollTop,
      b.getBoundingClientRect().top,
    ]);
    assert.ok(
      Math.abs(anchor[0] - after[0]) <= 2 &&
        Math.abs(anchor[1] - after[1]) <= 2,
      JSON.stringify({ kind, anchor, after }),
    );
  }
  await submit("连续翻阅");
  await suite.locator('[data-project="flow11"]').waitFor();
  await setTop(99999);
  await page.waitForFunction(() => !!window.releaseAppend);
  await main.evaluate((m) => {
    for (let i = 0; i < 8; i++) m.dispatchEvent(new Event("scroll"));
  });
  await frames();
  const count = () =>
    page.evaluate(
      () =>
        window.calls.filter(
          (r) =>
            r.op === "extensionSearch" &&
            r.query.search === "连续翻阅" &&
            r.query.loader === "paper" &&
            r.query.page.offset === 12,
        ).length,
    );
  assert.equal(await count(), 1);
  await page.evaluate(() => window.releaseAppend());
  await suite.getByRole("alert").filter({ hasText: "续载连接中断" }).waitFor();
  assert.equal(await suite.locator("[data-project]").count(), 12);
  await suite.getByRole("button", { name: "重试", exact: true }).click();
  await suite.locator('[data-project="flow23"]').waitFor();
  assert.equal(await count(), 2);
  await setTop(99999);
  await suite.locator('[data-project="flow35"]').waitFor();
  await setTop(99999);
  await suite.getByText("当前筛选已到底", { exact: true }).waitFor();
  assert.equal(await suite.locator("[data-project]").count(), 47);
  const card = suite.locator('[data-project="flow35"]');
  await card.scrollIntoViewIfNeeded();
  const returnY = await pos();
  await card.click();
  await suite.getByText("flow-0.jar", { exact: true }).waitFor();
  await setTop(99999);
  await suite.getByText("flow-15.jar", { exact: true }).waitFor();
  await setTop(99999);
  await suite.getByText("flow-17.jar", { exact: true }).waitFor();
  await suite.getByRole("button", { name: "返回资源列表" }).click();
  await frames();
  assert.equal(await card.evaluate((b) => b === document.activeElement), true);
  assert.ok(
    Math.abs(returnY - (await pos())) <= 2,
    "return to the opened card",
  );
  await page.setViewportSize({ width: 930, height: 740 });
  await search.focus();
  await setTop(150);
  await frames();
  if (process.env.YLMCL_CATALOG_EVIDENCE)
    await page.screenshot({
      path: process.env.YLMCL_CATALOG_EVIDENCE + "/搜索与连续列表.png",
    });
  console.log(
    "PASS one focus ring, narrow layout, stable filter at " +
      before +
      "px, 47 unique projects, retry same offset, 18 release files, return to " +
      returnY +
      "px",
  );
}

async function verifyCreateModes({ page, suite }) {
  await page.setViewportSize({ width: 390, height: 490 });
  const packs = suite.getByRole("button", { name: /社区整合包/ });
  await packs.click();
  await suite.getByText("curseforge-v1 整合包 8", { exact: true }).waitFor();
  await suite.getByText("modrinth-v2 整合包 8", { exact: true }).waitFor();
  assert.equal(await suite.locator(".pack-search select").inputValue(), "all");
  await suite.locator(".catalog-row").filter({hasText:"curseforge-v1 整合包 8"}).getByRole("button",{name:"选择版本"}).click();
  await page.waitForFunction(()=>window.packReleaseRequest?.source==="curseforge-v1" && window.packReleaseRequest.project_id==="pack8");
  await suite.locator(".pack-search").getByRole("button",{name:"搜索"}).click();
  await suite.getByText("modrinth-v2 整合包 8",{exact:true}).waitFor();
  const paper = suite
    .locator(".create-tabs button")
    .filter({ hasText: "Paper" });
  await paper.scrollIntoViewIfNeeded();
  const before = await paper.evaluate((b) => {
    const m = b.closest("main");
    m.scrollTop = Math.max(
      0,
      m.scrollTop +
        b.getBoundingClientRect().top -
        m.getBoundingClientRect().top -
        40,
    );
    window.__coreTab = b;
    return { y: m.scrollTop, top: b.getBoundingClientRect().top };
  });
  assert.ok(before.y > 30);
  await paper.click();
  await page.waitForFunction(() => !!window.paperReply);
  const anchored = () =>
    paper.evaluate((b) => ({
      same: window.__coreTab === b,
      focused: document.activeElement === b,
      top: b.getBoundingClientRect().top,
      y: b.closest("main").scrollTop,
    }));
  let a = await anchored();
  assert.ok(
    a.same && a.focused && Math.abs(a.top - before.top) <= 2,
    JSON.stringify({ before, a }),
  );
  await page.evaluate(() => window.paperReply());
  await suite.getByRole("checkbox", { name: /EULA/ }).waitFor();
  a = await anchored();
  assert.ok(Math.abs(a.y - before.y) <= 2);
  await suite
    .locator(".create-tabs button")
    .filter({ hasText: "原版" })
    .click();
  await page.setViewportSize({ width: 390, height: 740 });
  console.log(
    "PASS core mode selection retains the same focused tab and scroll position",
    before.y,
  );
}
