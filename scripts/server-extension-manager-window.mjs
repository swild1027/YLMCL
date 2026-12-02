import assert from "node:assert/strict";
import fs from "node:fs/promises";
import path from "node:path";
import { createHash } from "node:crypto";
import { execFile } from "node:child_process";
import { promisify } from "node:util";

export async function checkExtensionManager({
  inFrame,
  invoke,
  poll,
  capture,
  viewport,
  dir,
  data,
}) {
  const root = path.join(dir, "松林社区服"),
    plugins = path.join(root, "plugins");
  await fs.mkdir(plugins, { recursive: true });
  await fs.writeFile(
    path.join(root, "server.properties"),
    "motd=inventory fixture",
  );
  for (const [file, description, dependency] of [
    ["Core.jar", "为领地与传送插件提供共用服务。", ""],
    ["Homes.jar", "让玩家设置家并返回自己的传送点。", "Core"],
    ["Welcome.jar.disabled", "在玩家首次进入时发送欢迎消息。", ""],
  ]) {
    const title = file.split(".")[0];
    const input = path.join(dir, "metadata-" + title);
    await fs.mkdir(input);
    await fs.writeFile(
      path.join(input, "plugin.yml"),
      "name: " +
        title +
        "\nversion: '1.2'\nauthor: Test Team\ndescription: " +
        description +
        "\ndepend: [" +
        dependency +
        "]\n" +
        (title === "Homes" ? "commands: {home: {}}\n" : ""),
    );
    await promisify(execFile)(
      "pwsh",
      [
        "-NoProfile",
        "-Command",
        "[IO.Compression.ZipFile]::CreateFromDirectory($env:QA_INPUT,$env:QA_JAR)",
      ],
      {
        windowsHide: true,
        env: {
          ...process.env,
          QA_INPUT: input,
          QA_JAR: path.join(plugins, file),
        },
      },
    );
  }
  await fs.writeFile(path.join(plugins, "Unreadable.jar"), "not a jar");
  const { id } = await invoke("suite_request", {
    request: { op: "register", root },
  });
  const pending = async () =>
    (await invoke("suite_request", { request: { op: "pending", id } })).changes;
  await inFrame(
    `(async()=>{await listServers(${JSON.stringify(id)});await show("plugins")})()`,
  );
  const click = (label, scope = "document") =>
    poll(
      () =>
        inFrame(
          `(()=>{const b=[...${scope}.querySelectorAll("button")].find(n=>n.textContent.trim()===${JSON.stringify(label)} && n.getClientRects().length && !n.disabled);if(!b)return false;b.click();return true})()`,
        ),
      label,
    );
  const row = (file) =>
    "document.querySelector('[data-extension=\"" +
    file +
    '"]\')?.closest("li")';
  const find = (value) =>
    inFrame(
      `(()=>{const e=document.querySelector(".extension-filter input");Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,"value").set.call(e,${JSON.stringify(value)});e.dispatchEvent(new Event("input",{bubbles:true}));})()`,
    );
  await poll(
    () => inFrame('document.querySelectorAll(".extension-row").length===4'),
    "disabled and unreadable files remain visible",
  );
  await find("/home");
  await poll(
    () =>
      inFrame(
        'document.querySelectorAll(".extension-row").length===1 && !!document.querySelector(\'[data-extension="Homes.jar"]\')',
      ),
    "declared command owner",
  );
  await inFrame(
    "document.querySelector(\"[data-extension='Homes.jar']\").click();void 0",
  );
  await poll(
    () =>
      inFrame(
        'document.querySelector(".extension-detail")?.innerText.includes("Test Team")',
      ),
    "author and declared commands",
  );
  await capture("插件说明与命令");
  await find("");
  await click("计划停用", row("Core.jar"));
  assert.ok(
    (
      await inFrame('document.querySelector(".extension-impact").innerText')
    ).includes("Homes"),
  );
  await capture("插件管理-依赖影响");
  await click("仍然计划停用");
  await poll(
    () => inFrame('!!document.querySelector(".extension-state b")'),
    "queued",
  );
  assert.equal((await pending())[0].kind, "disable");
  await fs.access(path.join(plugins, "Core.jar"));
  await click("撤回此项", row("Core.jar"));
  await poll(
    async () => (await pending()).length === 0,
    "withdraw without touching disk",
  );
  await click("计划启用", row("Welcome.jar.disabled"));
  await poll(
    async () => (await pending())[0]?.kind === "enable",
    "enable dormant jar",
  );
  await viewport(390);
  await poll(() => inFrame("innerWidth===390"), "narrow window");
  const layout = await inFrame(
    `(async()=>{await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));const m=document.querySelector("main");return {page:document.body.dataset.page,width:m.clientWidth,scroll:m.scrollWidth,overflow:[...m.querySelectorAll("*")].filter(e=>e.getBoundingClientRect().right>innerWidth+1).map(e=>[e.tagName,e.className,e.textContent.slice(0,32)]).slice(0,8)}})()`,
  );
  if (layout?.page !== "plugins" || layout.scroll > layout.width)
    await capture("插件窄窗诊断");
  assert.equal(layout.page, "plugins", JSON.stringify(layout));
  assert.ok(layout.scroll <= layout.width, JSON.stringify(layout));
  await capture("插件管理-窄窗");
  await viewport(900);
  await click("查看改动与预览维护");
  await poll(
    () =>
      inFrame(
        'document.querySelector("#content")?.textContent.includes("重新启用插件")',
      ),
    "plan distinct from installed files",
  );
  await fs.access(path.join(plugins, "Welcome.jar.disabled"));
  await assert.rejects(fs.stat(path.join(plugins, "Welcome.jar")), {
    code: "ENOENT",
  });
  await capture("待执行改动");
  // A receipt written by the original library format must work unchanged,
  // including from management on an unrecognized server.
  const bytes = await fs.readFile(path.join(plugins, "Core.jar"));
  const hash = (alg, input) => createHash(alg).update(input).digest("hex");
  const choice = {
    project_id: "fixture",
    file_id: "legacy",
    game_version: "1.20.1",
    loader: "paper",
    sha1: hash("sha1", bytes),
    file_name: "Core.jar",
  };
  const key = hash("sha256", JSON.stringify(choice));
  const saved = path.join(data, "server-suite", "downloads", key);
  await fs.mkdir(saved, { recursive: true });
  await fs.writeFile(path.join(saved, "Core.jar"), bytes);
  await fs.writeFile(
    path.join(saved, "receipt.json"),
    JSON.stringify({ key, title: "旧版下载的 Core", choice, at: 1 }),
  );
  await inFrame('show("plugins");void 0');
  await click("查看下载文件");
  await poll(
    () =>
      inFrame(
        'document.querySelector(".catalog-suitability")?.textContent.includes("未识别")',
      ),
    "old local copy visible despite unknown core",
  );
  assert.equal(
    await inFrame(
      '[...document.querySelectorAll("button")].some(b=>b.textContent==="准备安装")',
    ),
    false,
  );
  const paper = path.join(dir, "Paper fixture"),
    boot = path.join(dir, "catalog bootstrap");
  await fs.mkdir(paper);
  await fs.mkdir(path.join(boot, "META-INF"), { recursive: true });
  await fs.writeFile(
    path.join(boot, "META-INF/MANIFEST.MF"),
    "Manifest-Version: 1.0\nMain-Class: io.papermc.paperclip.Main\n",
  );
  await fs.writeFile(path.join(boot, "version.json"), '{"id":"1.20.1"}');
  await promisify(execFile)(
    "pwsh",
    [
      "-NoProfile",
      "-Command",
      "[IO.Compression.ZipFile]::CreateFromDirectory($env:QA_INPUT,$env:QA_JAR)",
    ],
    {
      windowsHide: true,
      env: {
        ...process.env,
        QA_INPUT: boot,
        QA_JAR: path.join(paper, "server.jar"),
      },
    },
  );
  const registered = await invoke("suite_request", {
    request: { op: "register", root: paper },
  });
  await inFrame(
    "(async()=>{await listServers(" +
      JSON.stringify(registered.id) +
      ');await show("plugins")})()',
  );
  await click("查看下载文件");
  await click("准备安装");
  await click("查看待安装项");
  await poll(
    () =>
      inFrame(
        'document.querySelector(\'ul[aria-label="这台服的待安装项"]\')?.innerText.includes("Core")',
      ),
    "named pending item before it exists on disk",
  );
  await capture("旧下载-管理待安装项");
  await click("撤回安装");
  await poll(
    async () =>
      !(
        await invoke("suite_request", {
          request: { op: "pending", id: registered.id },
        })
      ).changes.length,
    "withdraw new installation",
  );
  await click("查看下载文件");
  await click("移除下载");
  await click("保留文件");
  await fs.access(path.join(saved, "Core.jar"));
  await click("移除下载");
  await click("确认移除下载");
  await poll(
    async () =>
      !(await invoke("suite_request", { request: { op: "extensionLibrary" } }))
        .items.length,
    "removed from library",
  );
  await assert.rejects(fs.stat(path.join(paper, "plugins", "Core.jar")), {
    code: "ENOENT",
  });
  assert.deepEqual(await fs.readFile(path.join(plugins, "Core.jar")), bytes);
  console.log(
    "PASS old-format receipt -> unknown server explanation -> compatible server -> named pending item -> withdraw -> remove local copy; installed original unchanged",
  );
  console.log(
    "PASS native inventory, /command search, dependency impact, reversible queue, disabled files, narrow layout and review without applying",
  );
}
