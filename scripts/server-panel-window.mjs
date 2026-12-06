import assert from "node:assert/strict";
import http from "node:http";
import { randomUUID } from "node:crypto";
import fs from "node:fs/promises";
import path from "node:path";

// Exercise the installed signed adapter and its real window. The HTTP peer is a local
// MCSManager contract fixture: no customer's panel, cloud account or live server.
export async function checkPanelWorkspace({
  inFrame,
  invoke,
  poll,
  capture,
  data,
  verifyNative,
}) {
  const key = randomUUID(),
    instance = "test-instance",
    daemon = "test-node";
  const writes = [];
  const archives = [],
    panelsnaps = [];
  let backupPerm = true,
    forceDone = false;
  let state = 0,
    rejectPower = false,
    disappear = false;
  let pteroIdentity = "full-instance-1234";
  let pteroSignal,
    pteroLogReads = 0,
    pteroReceiptReads = 0;
  let config = "max-players=20\nrcon.password=fixture-only\n";
  const peer = http.createServer((request, response) => {
    const u = new URL(request.url, "http://127.0.0.1");
    function send(value, status = 200) {
      response.writeHead(200, { "Content-Type": "application/json" });
      response.end(JSON.stringify({ status, data: value }));
    }
    if (u.pathname.startsWith("/desk/api/client")) {
      if (
        request.headers.authorization !== "Bearer " + key ||
        u.searchParams.has("apikey")
      ) {
        response.writeHead(403);
        response.end();
        return;
      }
      const out = (v) => {
        response.writeHead(200, { "Content-Type": "application/json" });
        response.end(JSON.stringify(v));
      };
      if (u.pathname === "/desk/api/client") {
        const pg = Number(u.searchParams.get("page") || 1);
        return out({
          data: [
            {
              attributes: {
                identifier: pg === 1 ? "primary" : "test1234",
                name: pg === 1 ? "正式服" : "翼龙测试",
              },
            },
          ],
          meta: { pagination: { current_page: pg, total_pages: 2 } },
        });
      }
      if (u.pathname === "/desk/api/client/servers/test1234")
        return out({
          attributes: {
            uuid: pteroIdentity,
            identifier: "test1234",
            name: "翼龙测试",
            feature_limits: { backups: 3 },
          },
          meta: {
            is_server_owner: false,
            user_permissions: [
              "control.start",
              "file.read-content",
              "backup.read",
              ...(backupPerm ? ["backup.create"] : []),
            ],
          },
        });
      const backupRow = (x) => ({
        attributes: {
          ...x,
          ...(forceDone
            ? {
                completed_at: "2026-01-01T00:01:00Z",
                is_successful: true,
                bytes: 12345,
              }
            : {}),
        },
      });
      if (u.pathname.startsWith("/desk/api/client/servers/test1234/backups/")) {
        pteroReceiptReads++;
        const item = panelsnaps.find(
          (s) => s.uuid === u.pathname.split("/").at(-1),
        );
        assert.ok(item);
        return out(backupRow(item));
      }
      if (u.pathname === "/desk/api/client/servers/test1234/backups") {
        if (request.method === "GET")
          return out({
            // Exercise pinning by the creation receipt when the selected page doesn't contain it.
            data: [],
            meta: {
              pagination: {
                total: panelsnaps.length,
                total_pages: panelsnaps.length ? 2 : 1,
                current_page: 1,
              },
            },
          });
        assert.equal(request.method, "POST");
        assert.ok(backupPerm);
        let body = "";
        request.on("data", (c) => (body += c));
        request.on("end", () => {
          const a = {
            name: JSON.parse(body).name,
            uuid: randomUUID(),
            is_successful: false,
            completed_at: null,
            created_at: "2026-01-01T00:00:00Z",
            bytes: 0,
          };
          panelsnaps.push(a);
          out({ attributes: a });
        });
        return;
      }
      if (u.pathname.endsWith("/resources"))
        return out({
          attributes: { current_state: pteroSignal ? "running" : "offline" },
        });
      if (
        u.pathname.endsWith("/files/contents") &&
        u.searchParams.get("file") === "/server.properties"
      ) {
        response.end(config);
        return;
      }
      if (u.pathname.endsWith("/files/contents")) {
        assert.equal(u.searchParams.get("file"), "/logs/latest.log");
        pteroLogReads++;
        response.end("fixture latest.log");
        return;
      }
      if (u.pathname.endsWith("/power") && request.method === "POST") {
        let body = "";
        request.on("data", (chunk) => (body += chunk));
        request.on("end", () => {
          pteroSignal = JSON.parse(body).signal;
          response.writeHead(204);
          response.end();
        });
        return;
      }
      response.writeHead(404);
      response.end();
      return;
    }
    if (
      u.searchParams.get("apikey") !== key ||
      request.headers["x-requested-with"] !== "XMLHttpRequest"
    )
      return send(null, 403);
    if (u.pathname === "/desk/api/auth")
      return send({
        instances: [
          { daemonId: daemon, instanceUuid: instance, nickname: "北岸测试服" },
          {
            daemonId: "second",
            instanceUuid: "official",
            nickname: "北岸正式服",
          },
        ],
      });
    if (
      u.searchParams.get("uuid") !== instance ||
      u.searchParams.get("daemonId") !== daemon
    )
      return send(null, 403);
    if (disappear) {
      response.destroy();
      return;
    }
    if (u.pathname === "/desk/api/files/list") {
      const all = [
        { name: "world", type: 0 },
        ...archives.map((name) => ({ name, type: 1, size: 16384 })),
      ].filter((i) => i.name.includes(u.searchParams.get("file_name") || ""));
      return send({ items: all, total: all.length });
    }
    if (u.pathname === "/desk/api/files/compress") {
      assert.equal(request.method, "POST");
      let body = "";
      request.on("data", (c) => (body += c));
      request.on("end", () => {
        const args = JSON.parse(body);
        assert.equal(args.type, 1);
        assert.deepEqual(args.targets, ["/world"]);
        archives.push(args.source.slice(1));
        send(true);
      });
      return;
    }
    if (u.pathname === "/desk/api/instance")
      return send({
        instanceUuid: instance,
        status: state,
        config: { nickname: "北岸测试服" },
        info: { mcPingOnline: false, currentPlayers: -1 },
      });
    if (u.pathname === "/desk/api/files/" && request.method === "PUT") {
      let body = "";
      request.on("data", (chunk) => (body += chunk));
      request.on("end", () => {
        assert.deepEqual(JSON.parse(body), { target: "/server.properties" });
        send(config);
      });
      return;
    }
    if (u.pathname === "/desk/api/protected_instance/outputlog")
      return send("[Server/INFO]: isolated panel receipt");
    if (
      request.method === "POST" &&
      [
        "/desk/api/protected_instance/open",
        "/desk/api/protected_instance/stop",
        "/desk/api/protected_instance/restart",
      ].includes(u.pathname)
    ) {
      if (rejectPower) return send(null, 403);
      writes.push({
        op: u.pathname.split("/").at(-1),
        id: u.searchParams.get("uuid"),
      });
      state = u.pathname.endsWith("/stop") ? 0 : 3;
      return send({ instanceUuid: instance });
    }
    send(null, 404);
  });
  await new Promise((resolve) => peer.listen(0, "127.0.0.1", resolve));
  const base = "http://127.0.0.1:" + peer.address().port + "/desk";
  const rpc = (op, input = {}) =>
    invoke("suite_request", { request: { op, ...input } });
  const click = async (label) => {
    const find =
      '[...document.querySelectorAll("button")].find(b=>b.textContent.trim()===' +
      JSON.stringify(label) +
      " && !b.disabled && b.getClientRects().length)";
    await poll(() => inFrame("!!(" + find + ")"), label);
    await inFrame("(" + find + ").click();void 0");
  };
  try {
    if (verifyNative) {
      await verifyNative({ base, key });
      assert.deepEqual(writes, [
        { op: "open", id: instance },
        { op: "stop", id: instance },
      ]);
      assert.equal(archives.length, 1);
      assert.equal(panelsnaps.length, 1);
      assert.equal(pteroSignal, "start");
      assert.equal(pteroLogReads, 1);
      assert.ok(pteroReceiptReads > 0);
      return;
    }
    await inFrame(
      'document.querySelector(".panel-connect") && [...document.querySelectorAll(".library-card")].find(n=>n.textContent.includes("连接远程面板")).click();void 0',
    );
    await inFrame(
      '(()=>{const box=document.querySelector(".panel-connect");for(const [field,value] of [[box.querySelector("input"),' +
        JSON.stringify(base) +
        '],[box.querySelector("input[type=password]"),' +
        JSON.stringify(key) +
        ']]){field.value=value;field.dispatchEvent(new Event("input"));}})()',
    );
    await click("读取可管理实例");
    await poll(
      () =>
        inFrame(
          '[...document.querySelectorAll(".panel-connect select")].at(-1)?.options.length===3',
        ),
      "panel instance selection",
    );
    await inFrame(
      '[...document.querySelectorAll(".panel-connect select")].at(-1).selectedIndex=1;void 0',
    );
    await click("验证并接入");
    await poll(
      () =>
        inFrame(
          'document.querySelector(".panel-status")?.textContent.includes("已停服")',
        ),
      "read-only status",
    );
    assert.equal(
      await inFrame(
        '[...document.querySelectorAll("button")].some(b=>b.textContent==="启动这台游戏服")',
      ),
      false,
    );
    const target = (await rpc("list")).find((x) => x.provider === "mcsm");
    assert.equal(target.name, "北岸测试服");
    await assert.rejects(
      rpc("panelCreateBackup", {
        id: target.id,
        folders: ["world"],
        requestId: "c".repeat(32),
      }),
      /没有开启/,
    );
    const envelope = await fs.readFile(
      path.join(data, "server-suite/data/panels", target.id + ".panel"),
    );
    assert.equal(envelope.includes(Buffer.from(key)), false);
    assert.equal(envelope.includes(Buffer.from(base)), false);
    await assert.rejects(
      rpc("panelPower", {
        id: target.id,
        action: "start",
        requestId: "1".repeat(32),
      }),
      /仅允许查看/,
    );
    await click("运行输出");
    await poll(
      () =>
        inFrame(
          'document.querySelector(".panel-output")?.textContent.includes("isolated panel receipt")',
        ),
      "target log",
    );
    await click("配置文件");
    await poll(
      () =>
        inFrame(
          'document.querySelector(".panel-observation")===null && document.body.innerText.includes("max-players=20")',
        ),
      "read remote config by target",
    );
    assert.equal(
      await inFrame('document.body.innerText.includes("fixture-only")'),
      false,
    );
    const original = await rpc("panelConfig", { id: target.id });
    const folder = path.join(path.dirname(data), "downloaded-config");
    await fs.mkdir(folder);
    config += "motd=updated\\n";
    await assert.rejects(
      rpc("panelSaveConfig", {
        id: target.id,
        folder,
        sha256: original.sha256,
      }),
      /配置已改变/,
    );
    const latest = await rpc("panelConfig", { id: target.id });
    await rpc("panelSaveConfig", {
      id: target.id,
      folder,
      sha256: latest.sha256,
    });
    assert.equal(
      await fs.readFile(path.join(folder, "server.properties"), "utf8"),
      config,
    );
    assert.deepEqual(writes, []);
    await rpc("panelConnect", {
      base,
      key,
      daemon,
      instance,
      power: true,
      backupWrite: true,
    });
    await inFrame(
      "(async()=>{await listServers(" +
        JSON.stringify(target.id) +
        ');await show("overview")})()',
    );
    await click("备份");
    await poll(
      () =>
        inFrame(
          '!![...document.querySelectorAll("#content label")].find(n=>n.textContent==="world")',
        ),
      "archive folder choices",
    );
    await inFrame(
      '[...document.querySelectorAll("#content label")].find(n=>n.textContent==="world").querySelector("input").click();void 0',
    );
    await click("提交停服 ZIP 归档");
    await poll(
      () => inFrame('document.body.innerText.includes("ZIP 文件可见")'),
      "archive is visible, not verified hot backup",
    );
    assert.equal(archives.length, 1);
    await capture("mcsm-archive");
    await click("运行");
    await click("启动这台游戏服");
    await poll(
      () =>
        inFrame(
          'document.querySelector(".panel-status")?.textContent.includes("进程运行中")',
        ),
      "power acknowledged and observed",
    );
    await assert.rejects(
      rpc("panelCreateBackup", {
        id: target.id,
        folders: ["world"],
        requestId: "d".repeat(32),
      }),
      /停服/,
    );
    assert.equal(archives.length, 1);
    const replay = await rpc("panelCreateBackup", {
      id: target.id,
      folders: ["world"],
      requestId: archives[0].slice("ylmcl-archive-".length, -4),
    });
    assert.equal(replay.name, archives[0]);
    assert.equal(archives.length, 1);
    const token = "b".repeat(32);
    await rpc("panelPower", {
      id: target.id,
      action: "restart",
      requestId: token,
    });
    await assert.rejects(
      rpc("panelPower", { id: target.id, action: "restart", requestId: token }),
      /已提交/,
    );
    rejectPower = true;
    await click("停止这台游戏服");
    await click("确认停止");
    await poll(
      () =>
        inFrame(
          'document.querySelector(".panel-observation")?.innerText.includes("403")',
        ),
      "provider denied control",
    );
    assert.equal(
      await inFrame(
        '[...document.querySelectorAll("button")].some(b=>b.textContent==="停止这台游戏服")',
      ),
      false,
    );
    disappear = true;
    await click("刷新状态");
    await poll(
      () =>
        inFrame(
          'document.querySelector(".panel-status")?.textContent.includes("状态未知")',
        ),
      "disconnected is not stopped",
    );
    await capture("panel-disconnected");
    disappear = false;
    await click("重新连接");
    await poll(
      () =>
        inFrame(
          'document.querySelector(".panel-status")?.textContent.includes("进程运行中")',
        ),
      "reconnect without repeating restart",
    );
    assert.deepEqual(writes, [
      { op: "open", id: instance },
      { op: "restart", id: instance },
    ]);
    await click("管理这条面板连接");
    await click("移除此连接");
    await poll(
      () => inFrame('!!document.querySelector(".library-choices")'),
      "returned to library after detaching",
    );
    assert.equal(
      (await rpc("list")).some((x) => x.provider === "mcsm"),
      false,
    );
    const ptero = {
      provider: "pterodactyl",
      base,
      key,
      power: true,
      backupWrite: true,
    };
    const page1 = await rpc("panelDiscover", { ...ptero, page: 1 });
    assert.equal(page1.next, 2);
    assert.equal(page1.instances[0].instance, "primary");
    const page2 = await rpc("panelDiscover", { ...ptero, page: page1.next });
    assert.equal(page2.next, null);
    const linked = await rpc("panelConnect", {
      ...ptero,
      instance: page2.instances[0].instance,
    });
    await inFrame(
      "(async()=>{await listServers(" +
        JSON.stringify(linked.id) +
        ');await show("overview")})()',
    );
    await click("备份");
    await click("创建面板备份");
    await poll(
      () =>
        inFrame(
          'document.querySelector("#content").innerText.includes("进行中")',
        ),
      "Pterodactyl accepted is not complete",
    );
    assert.equal(panelsnaps.length, 1);
    forceDone = true;
    await poll(
      () =>
        inFrame(
          'document.querySelector("#content").innerText.includes("面板报告已完成")',
        ),
      "native asynchronous completion",
    );
    await capture("ptero-backups");
    backupPerm = false;
    await assert.rejects(
      rpc("panelCreateBackup", { id: linked.id, requestId: "f".repeat(32) }),
      /配额|权限/,
    );
    assert.equal(panelsnaps.length, 1);
    await click("运行");
    await click("启动这台游戏服");
    await poll(
      () =>
        inFrame(
          'document.querySelector(".panel-status")?.textContent.includes("进程运行中")',
        ),
      "Pterodactyl observed running",
    );
    assert.equal(pteroSignal, "start");
    assert.equal(
      await inFrame(
        '[...document.querySelectorAll("button")].some(b=>b.textContent==="停止这台游戏服" || b.textContent==="重启这台游戏服")',
      ),
      false,
    );
    await assert.rejects(
      rpc("panelPower", {
        id: linked.id,
        action: "restart",
        requestId: "a".repeat(32),
      }),
      /未授予/,
    );
    await click("日志文件");
    await click("读取日志文件");
    await poll(
      () =>
        inFrame(
          'document.querySelector(".panel-output")?.textContent==="fixture latest.log"',
        ),
      "Pterodactyl read authorized log",
    );
    assert.equal(pteroLogReads, 1);
    pteroIdentity = "unexpected-replacement";
    await assert.rejects(rpc("panelStatus", { id: linked.id }), /身份已改变/);
    await assert.rejects(
      rpc("panelConnect", { ...ptero, instance: "test1234" }),
      /短 ID/,
    );
    pteroIdentity = "full-instance-1234";
    await click("运行");
    await click("管理这条面板连接");
    await click("移除此连接");
    await poll(
      () => inFrame('!!document.querySelector(".library-choices")'),
      "standalone connections unbound",
    );
    console.log(
      "PASS Pterodactyl Client API contract: pagination, identity, allowed signals, scoped on-demand log, disconnect without stopping",
    );
    console.log(
      "PASS MCSM contract: authenticated selection, encrypted binding, scoped power, no replay, read-only, denied access and disconnect recovery",
    );
  } finally {
    peer.closeAllConnections();
    await new Promise((resolve) => peer.close(resolve));
  }
}
