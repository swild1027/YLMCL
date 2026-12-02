import assert from "node:assert/strict";
import fs from "node:fs/promises";
import net from "node:net";
import path from "node:path";
import { randomUUID } from "node:crypto";
import { managerRpc } from "../server-adapters/forge-1.20.1/preview.mjs";

// Fresh local-only server. Inputs are read-only, never start the supplied instance.
export async function checkOnlinePoints({
  inFrame,
  invoke,
  poll,
  capture,
  dir,
  viewport,
}) {
  const {
    YLMCL_FORGE_RUNTIME: runtime,
    YLMCL_FORGE_MODS: mods,
    YLMCL_FORGE_WORLD: world,
    YLMCL_FORGE_EULA: eula,
    YLMCL_FORGE_JAVA: java,
  } = process.env;
  const fabric = process.env.YLMCL_FABRIC26_EXECUTABLE;
  for (const p of [runtime, fabric || mods, world, eula, java])
    assert.ok(p && path.isAbsolute(p));
  assert.equal((await fs.readFile(eula, "utf8")).trim(), "eula=true");
  const root = path.join(dir, fabric ? "Fabric 26.3 备份试验服" : "林间机械服");
  await fs.mkdir(root);
  await fs.symlink(
    path.join(runtime, "libraries"),
    path.join(root, "libraries"),
    "junction",
  );
  if (fabric) {
    // Prime the official executable's own installation cache with verified artifacts.
    const cache = path.join(root, ".fabric/server");
    await fs.mkdir(cache, { recursive: true });
    await fs.copyFile(
      path.join(runtime, "server.jar"),
      path.join(cache, "26.3-server.jar"),
    );
    await fs.copyFile(
      path.join(runtime, "fabric-server-launch.jar"),
      path.join(cache, "fabric-loader-server-0.20.1-minecraft-26.3.jar"),
    );
    await fs.symlink(
      path.join(runtime, "libraries"),
      path.join(cache, "libraries"),
      "junction",
    );
    await fs.copyFile(fabric, path.join(root, "开服.jar"));
  } else {
    for (const name of ["run.bat", "user_jvm_args.txt"])
      await fs.copyFile(path.join(runtime, name), path.join(root, name));
    await fs.cp(mods, path.join(root, "mods"), { recursive: true });
  }
  await fs.copyFile(eula, path.join(root, "eula.txt"));
  await fs.cp(world, path.join(root, "world"), { recursive: true });
  const sock = net.createServer();
  await new Promise((r) => sock.listen(0, "127.0.0.1", r));
  const port = sock.address().port;
  await new Promise((r) => sock.close(r));
  await fs.writeFile(
    path.join(root, "server.properties"),
    "server-ip=127.0.0.1\nserver-port=" +
      port +
      "\nonline-mode=false\nenable-query=false\nenable-rcon=false\nview-distance=2\nsimulation-distance=3\n",
  );
  const nonce = () => randomUUID().replaceAll("-", "");
  let id;
  const rpc = (op, args = {}) =>
    invoke("suite_request", { request: { op, id, ...args } });
  const click = (label) =>
    poll(
      () =>
        inFrame(
          `(() => { const b=[...document.querySelectorAll("button")].find(v=>v.textContent===${JSON.stringify(label)} && !v.disabled && v.getClientRects().length);if(!b)return false;b.click();return true;})()`,
        ),
      label,
    );
  const text = () => inFrame('document.querySelector("#content").innerText');
  id = (await rpc("register", { root })).id;
  const other = path.join(dir, "另一台未开服的测试实例");
  await fs.mkdir(other);
  await fs.writeFile(path.join(other,"server.properties"),"motd=second");
  const otherId = (await rpc("register",{root:other})).id;
  const prefs = await rpc("preferences");
  await rpc("savePreferences", {
    preferences: {
      ...prefs,
      java,
      jvmArgs: "-Xmx2900M -XX:ActiveProcessorCount=4",
    },
  });
  await inFrame(
    `(async()=>{await listServers(${JSON.stringify(id)});await show("overview")})()`,
  );
  try {
    await click("备份");
    if (fabric)
      await poll(
        async () => (await text())?.includes("Fabric ·"),
        "correct Fabric platform",
      );
    await click("启用在线取点…");
    await click("确认启用");
    await poll(
      async () => (await text())?.includes("已配置在线取点"),
      "enabled",
    );
    await capture("01-enabled");
    await click("运行");
    await click("启动服务器");
    await click("备份");
    await poll(
      async () => (await text())?.includes("在线取点已启用"),
      "active generation",
      1600,
    );
    const outside = path.join(dir, "链接保护样例");
    await fs.mkdir(outside);
    const redirect = path.join(root, "world", "qa-junction");
    await fs.symlink(outside, redirect, "junction");
    await click("创建在线回退点");
    await poll(
      async () => (await text())?.includes("没有发布回退点"),
      "failure receipt",
    );
    assert.equal((await rpc("worldPoints")).points.length, 0);
    assert.ok((await fs.lstat(redirect)).isSymbolicLink());
    await fs.unlink(redirect);
    const witness = path.join(root, "world", "ui-capture-witness.txt");
    assert.equal(
      (await rpc("onlinePointMode")).platform,
      fabric ? "Fabric" : "Forge",
      "report the provider that actually supplied the live server, not just a compatibility API",
    );
    assert.equal(
      await inFrame(
        'document.querySelector("#page-target .runtime-state").dataset.state',
      ),
      "running",
    );
    await fs.writeFile(witness, "before");
    await inFrame(
      'document.querySelector(".worldpoint-create input").value="第一次在线回退点";void 0',
    );
    await click("创建在线回退点");
    await click("运行");
    await click("终端");
    await poll(()=>inFrame('!!document.querySelector(".raw-terminal")'), "terminal available during capture");
    const switchTo = (target) => inFrame(`(async()=>{await listServers(${JSON.stringify(target)});await show("points")})()`);
    await switchTo(otherId);
    await poll(()=>inFrame('document.querySelector("#content").innerText.includes("还没有回退点")'), "second server has its own empty list");
    assert.equal(await rpc("pointActivity",{id:otherId}),null);
    await switchTo(id);
    await poll(
      async () => (await text())?.includes("回退点已保存 ·"),
      "sealed and ingested",
      1500,
    );
    await capture("02-live-receipt");
    for (const width of [900, 390]) {
      await viewport(width);
      await poll(
        () =>
          inFrame(
            `innerWidth===${width} && document.querySelector("main").scrollWidth<=document.querySelector("main").clientWidth`,
          ),
        "point layout " + width,
      );
      await capture("online-points-" + width);
    }
    await viewport(null);
    const point = (await rpc("worldPoints")).points[0];
    assert.equal(point.name, "第一次在线回退点");
    await fs.writeFile(witness, "after");
    const destination = path.join(dir, "恢复核对");
    await rpc("restoreWorldPoint", {
      requestId: nonce(),
      point: point.id,
      destination,
    });
    assert.equal(
      await fs.readFile(
        path.join(destination, "world", "ui-capture-witness.txt"),
        "utf8",
      ),
      "before",
    );
    assert.equal(await fs.readFile(witness, "utf8"), "after");
    assert.equal((await rpc("status")).state, "running");
    await assert.rejects(
      rpc("setOnlinePoints", { enabled: false, requestId: nonce() }),
    );
    await click("运行");
    await click("保存并停服");
    await poll(
      async () => (await rpc("status")).state === "stopped",
      "clean stop",
      500,
    );
    await click("备份");
    await click("关闭在线取点…");
    await click("确认关闭");
    await poll(
      async () => (await rpc("onlinePointMode")).enabled === false,
      "disabled",
    );
    assert.equal((await rpc("worldPoints")).points.length, 1);
    console.log(
      "PASS: native enable, real server start, online capture, restore copy, stop and disable",
      point.id,
    );
  } finally {
    // The workbench owns the JVM, not the WebView. Even a disconnected WebView
    // must not leave this particular disposable server running after a failed check.
    const suite = path.join(dir, "data/server-suite");
    const programs = await fs.readdir(path.join(suite, "program"), {
      withFileTypes: true,
    });
    const releases = programs.filter(
      (p) => p.isDirectory() && /^[a-f0-9]{64}$/.test(p.name),
    );
    assert.equal(
      releases.length,
      1,
      "one signed manager in this isolated test",
    );
    const cleanup = managerRpc(
      path.join(suite, "program", releases[0].name, "ylmcl-server-suite.exe"),
      path.join(suite, "data"),
    );
    if (
      !["stopped", "failed"].includes((await cleanup("status", { id })).state)
    )
      await cleanup("stop", { id, requestId: nonce() });
  }
}
