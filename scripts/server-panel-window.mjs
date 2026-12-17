import assert from "node:assert/strict";
import http from "node:http";
import { randomUUID } from "node:crypto";

// Local MCSManager and Pterodactyl contract fixture for GPUI.
export async function checkPanelWorkspace({ verifyNative }) {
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
  try {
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
  } finally {
    peer.closeAllConnections();
    await new Promise((resolve) => peer.close(resolve));
  }
}
