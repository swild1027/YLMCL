// Run from any directory with a Playwright Core module and an Edge executable.
// Exercises the suite's actual UI sources with a read-only, in-memory host.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";

const product=process.argv[4]==="--accepted";
if (process.argv.length !== (product?5:4))
  throw Error(
    "Usage: node probe-server-experience.mjs <playwright-core> <Edge>",
  );
const root = fileURLToPath(new URL("../../", import.meta.url));
const src = (name) => readFileSync(path.join(root, name));
const require = createRequire(path.join(root, "frontend/package.json"));
const { chromium } = require(path.resolve(process.argv[2]));
const { createElement } = require("react");
const { renderToStaticMarkup } = require("react-dom/server");
const icons = require("lucide-react");
const { buildSync } = require("esbuild");
const folder = path.join(root, "target/server-experience-study");
mkdirSync(folder, { recursive: true });
const out = mkdtempSync(path.join(folder, "observations-"));
const ui = "server-suite-ui/";
const modules = [
  "console",
  ...(product?["workspace","panels","worldpoints"]:[]),
  "dashboard",
  "virtual-list",
  "jvm-editor",
  "terminal",
  "config-editor",
  "backup-timeline",
  ...(product?["duty"]:[]),
];
const sources = [
  "index.html",
  "console.css",
  ...modules.map((k) => k + ".js"),
].map((file) => ui + file);
sources.push("frontend/src/launcher-theme.css");
const signatures = Object.fromEntries(
  sources.map((file) => [
    file,
    createHash("sha256").update(src(file)).digest("hex"),
  ]),
);
const iconNames = [
  "LayoutDashboard", "Users",
  "SlidersHorizontal",
  "FileCog",
  "Play",
  "Square",
  "Puzzle",
  "Archive",
  "Plus",
  "FolderOpen",
  "ArrowUpRight",
  "Server",
];
const iconMarkup = iconNames
  .map(
    (name) =>
      '<template id="icon-' +
      name +
      '">' +
      renderToStaticMarkup(
        createElement(icons[name], {
          size: 18,
          strokeWidth: 1.65,
          "aria-hidden": true,
        }),
      ) +
      "</template>",
  )
  .join("");
const vendor = buildSync({
  stdin: {
    contents:
      'import * as v from "@tanstack/virtual-core"; import * as y from "yaml"; window.SuiteVirtual=v; window.SuiteYaml=y;',
    resolveDir: path.join(root, "frontend"),
  },
  bundle: true,
  format: "iife",
  write: false,
  minify: true,
}).outputFiles[0].text;
const assets = new Map([
  [
    "/suite/index.html",
    [
      "text/html",
      src(ui + "index.html")
        .toString()
        .replace("__NAV_ICONS__", iconMarkup),
    ],
  ],
  [
    "/suite/console.js",
    [
      "text/javascript",
      [
        vendor,
        ...modules.map((name) => src(ui + name + ".js").toString()),
      ].join("\n"),
    ],
  ],
  [
    "/suite/console.css",
    [
      "text/css",
      Buffer.concat([
        src("frontend/src/launcher-theme.css"),
        src(ui + "console.css"),
        ...(product?[src(ui+"duty.css"),src(ui+"workspace.css")]:[]),
      ]),
    ],
  ],
  [
    "/suite/command_block.png",
    ["image/png", src("frontend/src/assets/covers/command_block.png")],
  ],
]);

function installHost({ remember, hold, stopped, product, hidden }) {
  const records = [
    {
      id: "live",
      name: "河谷生存",
      kind: "Paper",
      root: "D:\\Minecraft\\River",
    },
    {
      id: "lab",
      name: "插件试验服",
      kind: "Paper",
      root: "D:\\Minecraft\\Lab",
    },
  ];
  const snapshot = {
    id: "backup-example",
    createdAt: 1795888800,
    count: 46,
    trigger: "beforeMaintenance",
  };
  const calls = [];
  window.study = { calls, release: null };
  addEventListener("message", async (event) => {
    const { channel, serial, request } = event.data ?? {};
    if (
      channel !== "ylmcl.suite" ||
      !serial ||
      event.source !== document.querySelector("iframe").contentWindow
    )
      return;
    calls.push({
      op: request.op,
      id: request.id || "",
      ...(request.line ? { line: request.line } : {}),
    });
    let value;
    switch (request.op) {
      case "appearance":
        value = { theme: "dark", biome: "forest", reduceMotion: "true" };
        break;
      case "hello":
        value = { protocol: 1 };
        break;
      case "readView":
        value = { server: remember, page: "overview", drafts: [] };
        break;
      case "list":
        value = records;
        break;
      case "creationPending":
        value = false;
        break;
      case "status":
        value = {
          state: stopped ? "stopped" : "running",
          telemetry: stopped ? null : { tps: 19.9, lowTps: false },
        };
        break;
      case "lineage":
        value = null;
        break;
      case "details":
        value = {
          kind: "Paper",
          version: "1.21.1",
          port: 25565,
          worlds: ["河谷", "河谷_下界"],
          jars: ["paper.jar"],
          scripts: [],
        };
        break;
      case "preferences":
        value = {
          showWorlds: true,
          showBackups: product ? !hidden : !hold,
          showMaintenance: true,
          order: ["showWorlds", "showBackups", "showMaintenance"],
          clients: [],
          commands: [],
          jvmArgs: "-Xmx2G",
        };
        break;
      case "worldPoints":value={points:[],repositoryBytes:0};break;
      case "backupInventory":value={counts:{config:1},rows:[{path:"server.properties",category:"config",sha256:"1".repeat(64)}],total:1,next:null,external:[],checked:null};break;
      case "pendingSummary": value={count:1};break;
      case "trialCopies": value=[];break;
      case "latestBackup":
        if(hold){await new Promise(resolve=>{window.study.release=resolve;});}
        value=snapshot;break;
      case "pending":
        value = {
          revision: "fixture-r2",
          changes: [
            {
              kind: "config",
              target: "server.properties",
              name: "服务器说明",
              before: "motd=河谷",
              after: "motd=周末开荒",
            },
          ],
        };
        break;
      case "backups":
        if (hold) {
          hold = false;
          await new Promise((resolve) => {
            window.study.release = resolve;
          });
        }
        value = [snapshot];
        break;
      case "logTail":
        value = request.cursor
          ? { cursor: 12, reset: false, lines: ["There are 2 of a max of 20 players online: River, Birch"], channels: ["info"] }
          : {
              cursor: 11,
              reset: true,
              lines: [
                "There are 2 of a max of 20 players online: River, Birch",
              ],
              channels: ["info"],
            };
        break;
      case "command":
        if (request.line !== "list") throw Error("Unexpected command");
        value = null;
        break;
      case "plugins":
        value = [];
        break;
      case "scheduleInfo":
        value = null;
        break;
      case "templates":
      case "javaInventory":
        value = [];
        break;
      default:
        window.study.unexpected = request.op;
        event.source.postMessage(
          { serial, error: "Unexpected operation: " + request.op },
          "*",
        );
        return;
    }
    event.source.postMessage({ serial, value }, "*");
  });
}

const browser = await chromium.launch({
  executablePath: path.resolve(process.argv[3]),
  headless: true,
});
const observations = [],
  errors = [];
try {
  for (const [width, height] of [
    [1280, 820],
    [900, 620],
  ]) {
    for (const sample of [
      "slow-history",
      ...(product?["hidden-history"]:[]),
      "missing-target",
      "valid-target",
      "backup-actions",
    ]) {
      const p = await browser.newPage({
        viewport: { width, height },
        reducedMotion: "reduce",
        colorScheme: "dark",
        locale: "zh-CN",
        timezoneId: "Asia/Shanghai",
      });
      p.setDefaultTimeout(5500);
      p.on("pageerror", (error) => errors.push(error.message));
      const config = {
        remember:
          sample === "missing-target"
            ? "removed"
            : sample === "valid-target"
              ? "lab"
              : "live",
        product,hidden:sample==="hidden-history",hold:sample==="slow-history" || sample==="hidden-history",
        stopped: sample === "backup-actions",
      };
      await p.route("**/*", async (route) => {
        const url = new URL(route.request().url());
        assert.equal(url.origin, "https://suite-study.invalid");
        if (url.pathname === "/")
          return route.fulfill({
            contentType: "text/html",
            body:
              '<!doctype html><meta charset="utf-8"><style>*{margin:0}iframe{width:100vw;height:100vh;display:block;border:0}</style><script>(' +
              installHost.toString() +
              ")(" +
              JSON.stringify(config) +
              ')</script><iframe title="服主控制台" src="/suite/index.html"></iframe>',
          });
        const asset = assets.get(url.pathname);
        assert(asset, "Unexpected resource " + url.pathname);
        await route.fulfill({
          contentType: asset[0] + "; charset=utf-8",
          body: asset[1],
        });
      });
      await p.goto("https://suite-study.invalid/");
      const f = p.frameLocator("iframe"),
        btn = (name) => f.getByRole("button", { name, exact: true });
      const record = { width, height, sample, requested: config.remember };
      if(product && sample==="missing-target"){
        await f.getByRole("heading",{name:"我的服务器",exact:true}).waitFor();
        assert.equal(await f.locator("#server").inputValue(),"");
        assert.equal(await btn(product?"保存并停服":"保存并关闭").count(),0);
        assert.equal(await f.locator("nav button").count(),0);
        record.selected="";
      } else if(product && config.hold){
        await btn(product?"保存并停服":"保存并关闭").waitFor();
        assert(await btn(product?"保存并停服":"保存并关闭").isEnabled());
        const waiting=await p.evaluate(()=>typeof window.study.release==="function");
        if(config.hidden){
          assert.equal(waiting,false);
          assert.equal(await p.evaluate(()=>window.study.calls.filter(c=>["latestBackup","backups"].includes(c.op)).length),0);
        }else{await p.waitForFunction(()=>typeof window.study.release==="function");await p.evaluate(()=>window.study.release());}
        record.hidden=config.hidden;record.powerBefore=true;
      } else if (config.hold) {
        await p.waitForFunction(
          () => typeof window.study.release === "function",
        );
        await p.evaluate(
          () =>
            new Promise((done) =>
              requestAnimationFrame(() => requestAnimationFrame(done)),
            ),
        );
        record.stateBefore = await f
          .locator(".summary .runtime-state")
          .innerText();
        record.powerBefore = await btn(product?"保存并停服":"保存并关闭").count();
        assert.equal(record.powerBefore, 0);
        await p.evaluate(() => window.study.release());
        await btn(product?"保存并停服":"保存并关闭").waitFor();
        record.powerAfter = await btn(product?"保存并停服":"保存并关闭").isEnabled();
        record.hiddenHistory =
          (await f.getByText("最近备份", { exact: true }).count()) === 0;
        assert(record.hiddenHistory && record.powerAfter);
      } else if (sample === "backup-actions") {
        await btn(product?"备份":"时光机备份").click();
        if(product)await btn("整服备份").click();
        const restore=product?f.getByRole("button",{name:/^恢复到「/}):btn("局部恢复…");
        await restore.waitFor();
        record.scopeVisible = await restore.isVisible();
        if(product){
          const expand=btn("建立独立测试副本…");
          record.copyExpanded=(await expand.getAttribute("aria-expanded"))==="true";
          await expand.click();
        }else{
          const copy=f.locator(".backup-detail details");
          record.copyExpanded=await copy.evaluate(node=>node.open);
          await copy.locator(":scope > summary").click();
        }
        record.cloneVisible = await btn(product?"准备停止的副本":"创建本机测试服").isVisible();
        assert(
          record.scopeVisible && !record.copyExpanded && record.cloneVisible,
        );
        if (width === 1280)
          await p.screenshot({ path: path.join(out, "backups.png") });
      } else {
        await btn(product?"保存并停服":"保存并关闭").waitFor();
        record.selected = await f.locator("#server").inputValue();
        assert.equal(
          record.selected,
          sample === "valid-target" ? "lab" : "live",
        );
        record.powerEnabled = await btn(product?"保存并停服":"保存并关闭").isEnabled();
        assert(record.powerEnabled);
        record.rail = await f.locator("aside nav button").allTextContents();
        assert.deepEqual(record.rail, product ? ["运行","玩家","配置与扩展","备份"] : [
          "控制面板",
          "启动参数",
          "配置文件",
          "模组插件",
          "时光机备份",
        ]);
        if (sample === "valid-target") {
          await f.locator("#server").selectOption("live");
          await btn(product?"保存并停服":"保存并关闭").waitFor();
          if (width === 1280)
            await p.screenshot({ path: path.join(out, "dashboard.png") });
          await btn(product?"玩家":"玩家管理").click();
          await btn("查询在线玩家").click();
          if(product)await f.locator(".player-response").getByText("River, Birch").waitFor();
          else {await f.getByRole("heading",{name:"控制台",exact:true}).waitFor();await f.getByText(/There are 2 of a max of 20/).waitFor();}
          record.playerQuery = await p.evaluate(() =>
            window.study.calls.filter((c) => c.op === "command"),
          );
          assert.deepEqual(record.playerQuery, [
            { op: "command", id: "live", line: "list" },
          ]);
        }
      }
      record.powerWrites = await p.evaluate(
        () =>
          window.study.calls.filter((c) =>
            [
              "stop",
              "start",
              "maintain",
              "restore",
              "restoreScoped",
              "clone",
            ].includes(c.op),
          ).length,
      );
      assert.equal(record.powerWrites, 0);
      assert.equal(await p.evaluate(() => window.study.unexpected), undefined);
      observations.push(record);
      await p.close();
    }
  }
  assert.deepEqual(errors, []);
  const baseline = execFileSync("git", ["rev-parse", "HEAD"], {
    cwd: root,
    encoding: "utf8",
  }).trim();
  const report = {
    baseline,
    scope:
      "Isolated Edge, current suite UI sources, synthetic host data. No JVM, server directory, real player, destructive operation or remote service.",
    browser: browser.version(),
    signatures,
    observations,
  };
  writeFileSync(
    path.join(out, "observations.json"),
    JSON.stringify(report, null, 2) + "\n",
  );
  console.log(out);
} finally {
  await browser.close();
}
