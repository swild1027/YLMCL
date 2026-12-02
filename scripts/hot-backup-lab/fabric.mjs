// Real 26.3 dedicated server and vanilla client, no live authentication service.
import assert from "node:assert/strict";
import { execFile, spawn } from "node:child_process";
import { promisify } from "node:util";
import { randomUUID, createHash } from "node:crypto";
import fs from "node:fs/promises";
import net from "node:net";
import http from "node:http";
import path from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { managerRpc } from "../../server-adapters/forge-1.20.1/preview.mjs";
import { stopQaServer } from "./stop-server.mjs";

const [scratch, exe, java, runtime, game, natives, eula, sample] =
  process.argv.slice(2);
for (const p of [scratch, exe, java, runtime, game, natives, eula, sample])
  assert.ok(p && path.isAbsolute(p));
assert.equal((await fs.readFile(eula, "utf8")).trim(), "eula=true");
assert.ok(
  path.resolve(game).startsWith(path.resolve(scratch) + path.sep),
  "disposable client only",
);
const run = await fs.mkdtemp(path.join(scratch, "acceptance-"));
console.log(run);
const call = managerRpc(exe, path.join(run, "manager"));
const uid = () => randomUUID().replaceAll("-", "");
let id, live, port, client, closed;
const rpc = (op, args = {}) => call(op, { id, ...args });
const until = async (check, what, ms = 45000) => {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    const v = await check();
    if (v) return v;
    await sleep(100);
  }
  throw Error("timeout: " + what);
};
async function boot(name, restored, authEndpoint) {
  live = path.join(run, name);
  await fs.mkdir(live);
  for (const f of ["server.jar", "fabric-server-launch.jar"])
    await fs.copyFile(path.join(runtime, f), path.join(live, f));
  await fs.symlink(
    path.join(runtime, "libraries"),
    path.join(live, "libraries"),
    "junction",
  );
  await fs.copyFile(eula, path.join(live, "eula.txt"));
  if (restored)
    await fs.cp(path.join(restored, "world"), path.join(live, "world"), {
      recursive: true,
    });
  const socket = net.createServer();
  await new Promise((r) => socket.listen(0, "127.0.0.1", r));
  port = socket.address().port;
  await new Promise((r) => socket.close(r));
  const allowed =
    /^(difficulty|region-file-compression|sync-chunk-writes|generate-structures|white-list|enforce-whitelist)=/;
  const props = (await fs.readFile(sample, "utf8"))
    .split(/\r?\n/)
    .filter((l) => allowed.test(l));
  const buf = createHash("md5").update("OfflinePlayer:BackupProbe").digest();
  buf[6] = (buf[6] & 15) | 48;
  buf[8] = (buf[8] & 63) | 128;
  const uuid = buf
    .toString("hex")
    .replace(/^(........)(....)(....)(....)(.*)$/, "$1-$2-$3-$4-$5");
  await fs.writeFile(
    path.join(live, "whitelist.json"),
    JSON.stringify([{ uuid, name: "BackupProbe" }]),
  );
  await fs.writeFile(
    path.join(live, "server.properties"),
    [
      ...props,
      "server-ip=127.0.0.1",
      "server-port=" + port,
      "online-mode=" + Boolean(authEndpoint),
      "management-server-enabled=false",
      "enable-rcon=false",
      "enable-query=false",
      "enforce-secure-profile=" + Boolean(authEndpoint),
      "gamemode=creative",
      "view-distance=2",
      "simulation-distance=3",
      "pause-when-empty-seconds=1",
      "level-seed=27601",
      "",
    ].join("\n"),
  );
  const facts = await call("inspect", { root: live });
  assert.equal(facts.fabricLoader, "0.20.1");
  assert.equal(facts.launchJar, "fabric-server-launch.jar");
  id = (await call("register", { root: live })).id;
  if (!restored)
    await rpc("setOnlinePoints", { enabled: true, requestId: uid() });
  let jvmArgs = "-Xmx1500M -XX:ActiveProcessorCount=4";
  if (authEndpoint) {
    const agent = await fs.readFile(process.env.YLMCL_TEST_AUTHLIB);
    assert.equal(
      createHash("sha256").update(agent).digest("hex"),
      "9c7f4343e6c82034958ffb48c14a2cb0c85928be7283103ce17da00c6d5a7b10",
    );
    await fs.writeFile(path.join(live, "authlib-injector-1.2.8.jar"), agent, {
      flag: "wx",
    });
    jvmArgs += " -javaagent:authlib-injector-1.2.8.jar=" + authEndpoint;
  }
  await rpc("savePreferences", {
    preferences: {
      ...(await rpc("preferences")),
      java,
      jar: facts.launchJar,
      jvmArgs,
    },
  });
  await rpc("start", { java, jar: facts.launchJar, requestId: uid() });
  await until(
    async () => {
      const s = await rpc("status");
      assert.notEqual(s.state, "failed");
      return s.state === "running";
    },
    "server ready",
    180000,
  );
  if (!restored)
    await until(
      async () => (await rpc("onlinePointMode")).active,
      "game-thread capability",
    );
}
async function commands(...lines) {
  const { cursor } = await rpc("logTail");
  const mark = uid();
  for (const line of [...lines, "say " + mark]) await rpc("command", { line });
  return until(async () => {
    const { lines } = await rpc("logTail", { cursor });
    return lines.some((l) => l.includes(mark)) && lines.join("\n");
  }, mark);
}
async function join(attempt = 0) {
  const meta = JSON.parse(
    await fs.readFile(path.join(game, "versions/26.3/26.3.json"), "utf8"),
  );
  const cp = meta.libraries
    .filter(
      (l) =>
        !l.rules ||
        l.rules.every(
          (r) => r.action === "allow" && (!r.os || r.os.name === "windows"),
        ),
    )
    .filter((l) => !l.name.endsWith("-arm64") && !l.name.endsWith("-x86"))
    .map((l) => path.join(game, "libraries", l.downloads.artifact.path));
  cp.push(path.join(game, "versions/26.3/26.3.jar"));
  const args = [
    "-Xmx2G",
    "-XX:ActiveProcessorCount=4",
    "--enable-native-access=ALL-UNNAMED",
    "--add-exports",
    "java.base/jdk.internal.misc=ALL-UNNAMED",
    "-Dorg.lwjgl.librarypath=" + natives,
    "-Djava.library.path=" + natives,
    "-cp",
    cp.join(path.delimiter),
    meta.mainClass,
    "--username",
    "BackupProbe",
    "--uuid",
    "813c69b7dd8c314e8d1b869749485e4b",
    "--accessToken",
    "0",
    "--version",
    "26.3",
    "--gameDir",
    game,
    "--assetsDir",
    path.join(game, "assets"),
    "--assetIndex",
    meta.assetIndex.id,
    "--width",
    "640",
    "--height",
    "360",
    "--quickPlayMultiplayer",
    "127.0.0.1:" + port,
  ];
  const file = path.join(live, "client.args");
  await fs.writeFile(
    file,
    args
      .map((s) => '"' + s.replaceAll("\\", "/").replaceAll('"', '\\"') + '"')
      .join("\n"),
  );
  const { cursor } = await rpc("logTail");
  const log = await fs.open(
    path.join(live, attempt ? "client-retry.log" : "client.log"),
    "wx",
  );
  try {
    client = spawn(java, ["@" + file], {
      cwd: game,
      windowsHide: true,
      stdio: ["ignore", log.fd, log.fd],
    });
  } finally {
    await log.close();
  }
  closed = new Promise((r, j) => {
    client.once("close", (code, signal) => {
      console.log("Client exit", code, signal);
      r();
    });
    client.once("error", j);
  });
  try {
    await until(
      async () => {
        assert.equal(client.exitCode, null, "client exited; see " + file);
        return (await rpc("logTail", { cursor })).lines.some((l) =>
          l.includes("BackupProbe joined the game"),
        );
      },
      "real client join",
      150000,
    );
  } catch (e) {
    if (attempt || client.exitCode !== 3221225477) throw e;
    await closed;
    console.log(
      "Windows client exited with 0xC0000005 before join; retry the same running world once",
    );
    return join(1);
  }
}
async function leave() {
  if (!client) return;
  // Let SDL and the graphics driver release the disposable test window normally.
  if (client.exitCode === null && client.signalCode === null) {
    await promisify(execFile)(
      "powershell.exe",
      [
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        "$p=Get-Process -Id $env:YLMCL_QA_CLIENT_PID -ErrorAction Stop; if($p.ProcessName -eq 'java'){ $null=$p.CloseMainWindow() }",
      ],
      {
        windowsHide: true,
        timeout: 5000,
        env: { ...process.env, YLMCL_QA_CLIENT_PID: String(client.pid) },
      },
    ).catch(() => {});
    await Promise.race([closed, sleep(4000)]);
    if (client.exitCode === null && client.signalCode === null) client.kill();
  }
  await closed;
  client = null;
}
async function stop() {
  await leave();
  if (id) await stopQaServer(rpc);
}
const pos = "0 100 0",
  nether = "execute in minecraft:the_nether run ";
async function observe(after) {
  const log = await commands(
    "execute store result score chest lab run execute if items block " +
      pos +
      " container.* minecraft:diamond",
    "execute if score chest lab matches " +
      (after ? 0 : 1) +
      " run say CHEST_OK",
    "execute store result score bag lab run clear BackupProbe minecraft:diamond 0",
    "execute if score bag lab matches " + (after ? 1 : 0) + " run say BAG_OK",
    nether +
      "execute if block " +
      pos +
      (after ? " iron_block" : " gold_block") +
      " run say NETHER_OK",
    "execute as BackupProbe at @s if dimension " +
      (after ? "minecraft:the_nether" : "minecraft:overworld") +
      " run say PLAYER_DIM_OK",
  );
  for (const ok of ["CHEST_OK", "BAG_OK", "NETHER_OK", "PLAYER_DIM_OK"])
    assert.ok(log.includes(ok), log);
  return log;
}
const rows = [];
async function roundtrip() {
  await boot("live");
  const original = id;
  await until(
    async () => (await rpc("logTail")).lines.some((l) => l.includes("pausing")),
    "empty server paused",
  );
  const idle = await rpc("createOnlinePoint", {
    requestId: uid(),
    name: "空服暂停中",
  });
  assert.equal(idle.stagingRetained, false);
  await join();
  await commands("forceload add 0 0", nether + "forceload add 0 0");
  await until(
    async () =>
      (
        await commands(
          "execute if loaded " + pos + " run say OVER_OK",
          nether + "execute if loaded " + pos + " run say DIM_OK",
        )
      ).match(/OVER_OK[\s\S]*DIM_OK/),
    "dimensions loaded",
  );
  await commands(
    "scoreboard objectives add lab dummy",
    "clear BackupProbe minecraft:diamond",
    "setblock " + pos + " chest",
    "item replace block " + pos + " container.0 with minecraft:diamond 1",
    nether + "setblock " + pos + " gold_block",
  );
  await observe(false);
  rows.push(
    await rpc("createOnlinePoint", { requestId: uid(), name: "转移前" }),
  );
  await commands(
    "item replace block " + pos + " container.0 with air",
    "give BackupProbe minecraft:diamond 1",
    nether + "tp BackupProbe 2 105 2",
    nether + "setblock " + pos + " iron_block",
  );
  await observe(true);
  rows.push(
    await rpc("createOnlinePoint", { requestId: uid(), name: "转移后" }),
  );
  await commands("kick BackupProbe QA");
  await stop();
  for (const [n, point] of rows.entries()) {
    id = original;
    const dest = path.join(run, "restored-" + n);
    await rpc("restoreWorldPoint", {
      point: point.id,
      destination: dest,
      requestId: uid(),
    });
    assert.ok((await fs.readdir(path.join(dest, "world", "players"))).length);
    await boot("boot-" + n, dest);
    await join();
    point.readback = await observe(n === 1);
    await stop();
  }
  await fs.writeFile(
    path.join(run, "result.json"),
    JSON.stringify({ idle, rows }, null, 2),
  );
  console.log("PASS two complete restores and idle capture");
}
async function authStartup() {
  let reads = 0;
  const api = http.createServer((req, res) => {
    if (req.method !== "GET" || req.url !== "/") {
      res.writeHead(404).end();
      return;
    }
    reads++;
    res.writeHead(200, { "Content-Type": "application/json" }).end(
      JSON.stringify({
        meta: {
          serverName: "Isolated QA",
          implementationName: "ylmcl-qa",
          implementationVersion: "1",
        },
        skinDomains: [],
      }),
    );
  });
  await new Promise((r) => api.listen(0, "127.0.0.1", r));
  const endpoint = "http://127.0.0.1:" + api.address().port + "/";
  try {
    await boot("auth-startup", null, endpoint);
    assert.ok(
      reads > 0,
      "official agent should have read the isolated metadata",
    );
    const before = await fs.readFile(path.join(live, "server.properties"));
    const prefs = await rpc("preferences");
    assert.ok(prefs.jvmArgs.includes("-javaagent:"));
    const point = await rpc("createOnlinePoint", {
      requestId: uid(),
      name: "外置认证参数共存",
    });
    assert.deepEqual(
      await fs.readFile(path.join(live, "server.properties")),
      before,
    );
    assert.equal((await rpc("preferences")).jvmArgs, prefs.jvmArgs);
    await fs.writeFile(
      path.join(run, "auth-startup.json"),
      JSON.stringify({
        reads,
        id: point.id,
        unchanged: true,
        loginTested: false,
      }),
    );
    console.log(
      "PASS official agent startup, local metadata, online-mode=true, settings unchanged",
    );
  } finally {
    try {
      await stop();
    } finally {
      await new Promise((r) => api.close(r));
    }
  }
}
try {
  if (process.env.YLMCL_TEST_AUTHLIB) await authStartup();
  if (!process.argv.includes("--auth-only")) await roundtrip();
} finally {
  await stop();
}
