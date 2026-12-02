// Explicit online acceptance: read public Modrinth releases; never execute the downloaded JARs.
import assert from "node:assert/strict";
import fs from "node:fs/promises";
import path from "node:path";
import { createHash } from "node:crypto";
import { execFile } from "node:child_process";
import { promisify } from "node:util";
const exec = promisify(execFile);

export async function checkExtensionDownload({
  inFrame,
  invoke,
  poll,
  capture,
  viewport,
  dir,
  data,
}) {
  const call = (op, args = {}) =>
    invoke("suite_request", { request: { op, ...args } });
  async function fixture(kind) {
    const root = path.join(dir, kind + " 目录试验服"),
      inputs = path.join(dir, kind + " bootstrap");
    await fs.mkdir(path.join(inputs, "META-INF"), { recursive: true });
    await fs.mkdir(root);
    const main =
      kind === "Vanilla"
        ? "net.minecraft.server.Main"
        : kind === "Paper"
          ? "io.papermc.paperclip.Main"
          : "net.fabricmc.installer.ServerLauncher";
    await fs.writeFile(
      path.join(inputs, "META-INF/MANIFEST.MF"),
      "Manifest-Version: 1.0\nMain-Class: " + main + "\n",
    );
    await fs.writeFile(path.join(inputs, "version.json"), '{"id":"1.20.1"}');
    await fs.writeFile(
      path.join(inputs, "install.properties"),
      "game-version=1.20.1\nfabric-loader-version=0.16.0\n",
    );
    await exec(
      "pwsh",
      [
        "-NoProfile",
        "-Command",
        "[IO.Compression.ZipFile]::CreateFromDirectory($env:TEST_JAR_INPUT,$env:TEST_JAR_OUTPUT)",
      ],
      {
        windowsHide: true,
        env: {
          ...process.env,
          TEST_JAR_INPUT: inputs,
          TEST_JAR_OUTPUT: path.join(root, "server.jar"),
        },
      },
    );
    return { root, id: (await call("register", { root })).id };
  }
  const click = (label) =>
    poll(
      () =>
        inFrame(
          `(()=>{const b=[...document.querySelectorAll("button")].find(n=>!n.disabled && n.getClientRects().length && n.textContent.trim()===${JSON.stringify(label)});if(!b)return false;b.click();return true})()`,
        ),
      label,
      400,
    );
  for (const [kind, term, project] of [
    ["Fabric", "FerriteCore", "uXXizFIs"],
    ["Paper", "ViaVersion", "P1OZGk5p"],
    ["Vanilla", "Hopo Better Underwater Ruins", "BuWCQzqf"],
  ]) {
    const { id, root } = await fixture(kind);
    await inFrame(
      `(async()=>{await listServers(${JSON.stringify(id)});await show("downloads")})()`,
    );
    await poll(
      () => inFrame('!!document.querySelector(".catalog-search-term input")'),
      "search controls",
    );
    assert.equal(
      await inFrame('document.querySelector(".catalog-game").value'),
      "1.20.1",
    );
    await inFrame(
      `(()=>{const input=document.querySelector(".catalog-search-term input");Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,"value").set.call(input,${JSON.stringify(term)});input.dispatchEvent(new Event("input",{bubbles:true}));})()`,
    );
    await click("搜索");
    await poll(
      () =>
        inFrame(
          'document.querySelector(".catalog-file-filter h2")?.textContent==="搜索结果"',
        ),
      "search submitted inside sandbox",
    );
    const searchResult = await poll(
      () =>
        inFrame(
          `document.querySelector('[data-project="${project}"]') ? "found" : document.querySelector(".catalog-feedback[role=alert]")?.innerText || (document.querySelector(".catalog-feedback")?.textContent.includes("没有匹配项目")?"empty":null)`,
        ),
      "real " + kind + " catalog",
      500,
    );
    if (searchResult !== "found") await capture(kind + "-来源回执");
    assert.equal(searchResult, "found");
    await capture(kind + "-资源搜索");
    await inFrame(
      `document.querySelector('[data-project="${project}"]').click();void 0`,
    );
    const stage = kind !== "Vanilla";
    if (!stage)
      assert.equal(
        await inFrame(
          '[...document.querySelectorAll("button")].some(b=>b.textContent==="下载并准备安装")',
        ),
        false,
      );
    if (kind === "Paper") {
      // A real acquisition and native task handle, not a simulated progress bar.
      await click("下载并准备安装");
      const transfer = await poll(
        async () => (await call("extensionActivity")).active[0],
        "native transfer admitted",
      );
      const control = (action) =>
        call("extensionControl", {
          key: transfer.key,
          task: transfer.task,
          action,
        });
      assert.equal((await control("pause")).active[0].phase, "paused");
      await poll(
        () =>
          inFrame(
            'document.querySelector(".catalog-transfer")?.innerText.includes("已暂停")',
          ),
        "pause acknowledged in window",
      );
      await capture("下载可暂停和取消");
      await click("取消下载");
      await poll(
        () =>
          inFrame(
            'document.querySelector(".catalog-notice")?.innerText.includes("已取消下载")',
          ),
        "cancelled without success notice",
      );
      assert.equal((await call("pending", { id })).changes.length, 0);
      assert.equal(
        (await call("extensionLibrary")).items.some(
          (r) => r.choice.project_id === project,
        ),
        false,
      );
    }
    await click(stage ? "下载并准备安装" : "只下载");
    const started = Date.now();
    let lastProgress = started,
      previous = "";
    for (;;) {
      const status = await inFrame(
        '({ok:document.querySelector(".catalog-notice[role=status]")?.innerText.match(/待执行改动|已下载并校验/),error:document.querySelector(".catalog-notice[role=alert]")?.innerText})',
      );
      if (status?.error) throw Error(status.error);
      if (status?.ok) break;
      const progress = JSON.stringify((await call("extensionActivity")).active);
      if (progress !== previous) {
        lastProgress = Date.now();
        previous = progress;
      }
      if (Date.now() - lastProgress > 90000 || Date.now() - started > 480000) {
        await capture(kind + "-下载诊断");
        throw Error(
          "no completed transfer: " +
            progress +
            " · " +
            (await inFrame(
              'document.querySelector("#content")?.innerText.slice(-600)',
            )),
        );
      }
      await new Promise((resolve) => setTimeout(resolve, 400));
    }
    const plan = await call("pending", { id });
    assert.equal(plan.changes.length, stage ? 1 : 0);
    if (stage) {
      const row = plan.changes[0];
      assert.equal(row.kind, kind === "Paper" ? "install" : "modInstall");
      assert.equal(row.choice.project_id, project);
      const location =
        kind === "Paper"
          ? path.join(root, "plugins", row.target)
          : path.join(root, row.target);
      await assert.rejects(fs.stat(location), { code: "ENOENT" });
    }
    const library = await call("extensionLibrary");
    const item = library.items.find((r) => r.choice.project_id === project);
    if (!stage) assert.match(item.choice.file_name, /\.zip$/i);
    const bytes = await fs.readFile(
      path.join(
        data,
        "server-suite/downloads",
        item.key,
        item.choice.file_name,
      ),
    );
    assert.equal(
      createHash("sha1").update(bytes).digest("hex"),
      item.choice.sha1,
    );
    await click("已下载");
    await poll(
      () =>
        inFrame(
          `document.querySelector(".catalog-file-list")?.innerText.includes(${JSON.stringify(item.choice.file_name)})`,
        ),
      "local receipt",
    );
    await viewport(390);
    await poll(
      () =>
        inFrame(
          'innerWidth===390 && document.querySelector("main").scrollWidth<=document.querySelector("main").clientWidth',
        ),
      "narrow download shelf fits",
    );
    await capture(kind + "-已下载窄窗");
    await viewport(900);
    console.log(
      "PASS",
      kind,
      stage
        ? "real catalog → verified file → maintenance draft;"
        : "mixed release → exact verified data ZIP;",
      item.choice.file_name,
      "not written into live server",
    );
  }
}

// Read-only online acceptance. The browser fixtures separately hold slow and failed pages.
export async function checkExtensionBrowsing({
  focusSearch,
  inFrame,
  poll,
  capture,
  viewport,
}) {
  await viewport(1160);
  await inFrame('show("downloads");void 0');
  const count = () =>
    inFrame('document.querySelectorAll(".catalog-card").length');
  await poll(
    async () => (await count()) >= 12,
    "first public catalog page",
    600,
  );
  await focusSearch();
  await poll(
    () =>
      inFrame(
        'document.querySelector(".catalog-search-term").matches(":focus-within")',
      ),
    "focused native search control",
  );
  const focus = await inFrame(
    '(()=>{const input=document.querySelector(".catalog-search-term input"),main=document.querySelector("main");input.focus();main.scrollTop=140;return {inner:getComputedStyle(input).outlineStyle,outer:getComputedStyle(input.parentElement).outlineStyle,y:main.scrollTop}})()',
  );
  assert.equal(focus.inner, "none");
  assert.equal(focus.outer, "solid");
  assert.ok(focus.y > 40);
  await capture("搜索框焦点");
  await inFrame(
    '(()=>{const s=document.querySelector(".catalog-search select");s.value="spigot";s.dispatchEvent(new Event("change",{bubbles:true}));})()',
  );
  await poll(
    () =>
      inFrame(
        'document.querySelector(".catalog-file-filter small")?.textContent.includes("Spigot") && document.querySelectorAll(".catalog-card").length>=12',
      ),
    "Spigot results",
    600,
  );
  const y = await inFrame('document.querySelector("main").scrollTop');
  assert.ok(
    Math.abs(y - focus.y) <= 2,
    JSON.stringify({ previous: focus.y, y }),
  );
  const first = await count();
  await inFrame(
    'const pane=document.querySelector("main");pane.scrollTop=pane.scrollHeight;void 0',
  );
  await poll(
    async () => (await count()) > first,
    "real continuous append",
    600,
  );
  const rows = await count();
  const opened = await inFrame(
    '(()=>{const m=document.querySelector("main"),b=document.querySelectorAll(".catalog-card")[15];b.scrollIntoView({block:"center"});const y=m.scrollTop;b.click();return {y,id:b.dataset.project}})()',
  );
  await poll(
    () => inFrame('!!document.querySelector(".catalog-back")'),
    "file view",
  );
  await inFrame('document.querySelector(".catalog-back").click();void 0');
  await poll(
    () =>
      inFrame(
        "document.activeElement?.dataset.project===" +
          JSON.stringify(opened.id),
      ),
    "original project focused",
  );
  assert.ok(
    Math.abs(
      (await inFrame('document.querySelector("main").scrollTop')) - opened.y,
    ) <= 2,
  );
  await capture("连续浏览返回原插件");
  await viewport(390);
  await poll(
    () =>
      inFrame(
        'innerWidth===390 && document.querySelector("main").scrollWidth<=document.querySelector("main").clientWidth',
      ),
    "narrow catalog fits",
  );
  console.log(
    "PASS signed WebView public catalog: one focus outline, stable core filter",
    y,
    "px, projects",
    first,
    "→",
    rows,
    "return to",
    opened.y,
    "px",
  );
}
