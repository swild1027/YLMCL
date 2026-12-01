// Isolated Forge 47.4.0 round trip. Never launch the source server.
import {
  requestView,
  managerRpc,
} from "../../server-adapters/forge-1.20.1/preview.mjs";
import fs from "node:fs/promises";
import path from "node:path";
import net from "node:net";
import assert from "node:assert/strict";
import { createHash, randomUUID, randomFillSync } from "node:crypto";
import { createRequire } from "node:module";
import { spawn } from "node:child_process";
import { setTimeout as sleep } from "node:timers/promises";

const [scratch, libs, java, adapter, eula, engine, modules, modDir] =
  process.argv.slice(2);
for (const p of [scratch, libs, java, adapter, eula, engine, modules])
  assert.ok(p && path.isAbsolute(p), "Supply absolute fixture paths");
assert.equal((await fs.readFile(eula, "utf8")).trim(), "eula=true");
const run = await fs.mkdtemp(path.join(scratch, modDir ? "pack-" : "player-"));
let session, registered;
const manager = path.join(run, "manager");
const mc = createRequire(path.join(modules, "package.json"))(
  "minecraft-protocol",
);
const uuid = () => randomUUID().replaceAll("-", "");
const results = [];
let server, bot, clientPid, clientGuard;
const clientFixture = process.env.YLMCL_FORGE_QA_CLIENT;
const hasPlayer = !modDir || !!clientFixture;
console.log(run);

async function until(check, timeout = 15000) {
  const end = Date.now() + timeout;
  while (Date.now() < end) {
    const value = await check();
    if (value) return value;
    if (server && server.proc.exitCode !== null)
      throw Error(server.log.slice(-1800));
    await sleep(30);
  }
  throw Error("Timeout: " + server?.log.slice(-1800));
}
async function start(name, restore) {
  const dir = path.join(run, name);
  await fs.mkdir(dir);
  await fs.symlink(libs, path.join(dir, "libraries"), "junction");
  if (modDir) await fs.cp(modDir, path.join(dir, "mods"), { recursive: true });
  else await fs.mkdir(path.join(dir, "mods"));
  await fs.copyFile(adapter, path.join(dir, "mods/ylmcl-capture.jar"));
  await fs.copyFile(eula, path.join(dir, "eula.txt"));
  if (restore)
    await fs.cp(path.join(restore, "world"), path.join(dir, "world"), {
      recursive: true,
    });
  const sock = net.createServer();
  await new Promise((r) => sock.listen(0, "127.0.0.1", r));
  const port = sock.address().port;
  await new Promise((r) => sock.close(r));
  await fs.writeFile(
    path.join(dir, "server.properties"),
    [
      "server-ip=127.0.0.1",
      "server-port=" + port,
      "online-mode=false",
      "enforce-secure-profile=false",
      "enable-rcon=false",
      "enable-query=false",
      "view-distance=2",
      "simulation-distance=3",
      "level-seed=27601",
      "difficulty=peaceful",
      "gamemode=creative",
      "",
    ].join("\n"),
  );
  if (!registered) {
    registered = (await rpc("register", { root: dir })).id;
    session = (await rpc("forgeCaptureSession")).session;
  }
  const proc = spawn(
    java,
    [
      "-XX:ActiveProcessorCount=4",
      "-Xms256M",
      modDir ? "-Xmx2900M" : "-Xmx1024M",
      "-Dylmcl.capture.session=" + session,
      "@libraries/net/minecraftforge/forge/1.20.1-47.4.0/win_args.txt",
      "nogui",
    ],
    { cwd: dir, windowsHide: true },
  );
  server = {
    proc,
    dir,
    log: "",
    closed: new Promise((r) => proc.once("close", r)),
  };
  const s = server;
  proc.stdout.on("data", (d) => {
    s.log += d;
  });
  proc.stderr.on("data", (d) => {
    s.log += d;
  });
  await until(() => s.log.match(/Done \([\d.]+s\)!/), 240000);
  if (clientFixture) {
    // Explicit disposable client fixture; never edit a player's own version profile.
    const fixture = JSON.parse(await fs.readFile(clientFixture, "utf8"));
    assert.ok(
      path.resolve(fixture.game).startsWith(path.resolve(scratch) + path.sep),
    );
    const profile = path.join(
      fixture.game,
      "versions",
      fixture.version,
      fixture.version + ".json",
    );
    const metadata = JSON.parse(await fs.readFile(fixture.original, "utf8"));
    metadata.arguments.game.push("--quickPlayMultiplayer", "127.0.0.1:" + port);
    await fs.writeFile(profile, JSON.stringify(metadata));
    // The game can inherit the launcher's stdout handle after the CLI exits.
    // Wait for the CLI process, not EOF on a pipe still owned by the game.
    const reportPath = path.join(dir, "client-launch.json");
    const output = await fs.open(reportPath, "wx"),
      errors = await fs.open(reportPath + ".err", "wx");
    try {
      const cli = spawn(
        fixture.cli,
        [
          "launch",
          "--version",
          fixture.version,
          "--game-dir",
          fixture.game,
          "--player-name",
          "BackupProbe",
          "--java",
          java,
          "--memory-mb",
          "2900",
          "--json",
        ],
        { windowsHide: true, stdio: ["ignore", output.fd, errors.fd] },
      );
      const code = await new Promise((resolve, reject) => {
        cli.once("exit", resolve);
        cli.once("error", reject);
      });
      assert.equal(code, 0, "Client launch failed; see " + reportPath);
    } finally {
      await output.close();
      await errors.close();
    }
    const report = JSON.parse(await fs.readFile(reportPath, "utf8"));
    clientPid = report.pid;
    assert.ok(Number.isInteger(clientPid) && clientPid > 0);
    // Hold an OS process handle: never kill a recycled PID after a client crash.
    clientGuard = spawn(
      "powershell.exe",
      [
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        "$p=Get-Process -Id $env:YLMCL_QA_PID -ErrorAction Stop; $null=$p.Handle; " +
          "$c=(Get-CimInstance Win32_Process -Filter ('ProcessId='+$p.Id)).CommandLine; " +
          "if (!$c.Contains($env:YLMCL_QA_GAME) -or !$c.Contains($env:YLMCL_QA_PEER)) {exit 2}; " +
          "$null=[Console]::ReadLine(); if (!$p.HasExited) {$p.Kill()}",
      ],
      {
        windowsHide: true,
        stdio: ["pipe", "ignore", "ignore"],
        env: {
          ...process.env,
          YLMCL_QA_PID: String(clientPid),
          YLMCL_QA_GAME: path.resolve(fixture.game),
          YLMCL_QA_PEER: "127.0.0.1:" + port,
        },
      },
    );
    clientGuard.stdin.on("error", () => {});
    await until(() => s.log.includes("BackupProbe joined the game"), 180000);
  } else if (!modDir) {
    bot = mc.createClient({
      host: "127.0.0.1",
      port,
      auth: "offline",
      username: "BackupProbe",
      version: "1.20.1",
    });
    bot.on("error", (e) => console.error(e.message));
    bot.on("position", (p) =>
      bot.write("teleport_confirm", { teleportId: p.teleportId }),
    );
    await until(() => s.log.includes("BackupProbe joined the game"));
  }
}
async function stop() {
  bot?.end();
  bot = null;
  if (!server) return;
  const s = server;
  if (s.proc.exitCode === null) {
    s.proc.stdin.write("stop\n");
    const timer = setTimeout(() => s.proc.kill(), 25000);
    await s.closed;
    clearTimeout(timer);
  }
  await fs.writeFile(path.join(s.dir, "lab-console.log"), s.log);
  server = null;
  closeClient();
}
function closeClient() {
  if (clientPid) {
    clientGuard?.stdin.end("\n");
    clientGuard = null;
    clientPid = null;
  }
}
async function commands(...lines) {
  const offset = server.log.length,
    stamp = uuid();
  server.proc.stdin.write([...lines, "say " + stamp].join("\n") + "\n");
  await until(() => server.log.slice(offset).includes(stamp));
  return server.log.slice(offset);
}
const point = () => requestView(session);
const callManager = managerRpc(engine, manager);
const rpc = (op, args = {}) => callManager(op, { id: registered, ...args });
async function hashes(dir) {
  const files = {};
  async function walk(rel) {
    for (const e of await fs.readdir(path.join(dir, rel), {
      withFileTypes: true,
    })) {
      const p = path.join(rel, e.name);
      if (e.isDirectory()) await walk(p);
      else {
        assert.ok(e.isFile());
        const hash = createHash("sha256");
        const file = await fs.open(path.join(dir, p));
        try {
          for await (const b of file.createReadStream({ autoClose: false }))
            hash.update(b);
        } finally {
          await file.close();
        }
        files[p] = hash.digest("hex");
      }
    }
  }
  await walk("");
  return files;
}
const chest = "0 100 0",
  nether = "execute in minecraft:the_nether run ";
async function observe(after) {
  const log = await commands(
    "execute " +
      (after ? "unless" : "if") +
      " data block " +
      chest +
      (after
        ? ' Items[{id:"minecraft:diamond"}]'
        : ' Items[{id:"minecraft:diamond",Count:1b}]') +
      " run say CHEST_OK",
    nether +
      "execute if block " +
      chest +
      (after ? " minecraft:iron_block" : " minecraft:gold_block") +
      " run say DIM_OK",
    ...(modDir
      ? [
          "execute if block 1 100 0 " +
            (after ? "minecraft:air" : "create:creative_motor") +
            " run say MACHINE_OK",
          "data get block 2 100 0",
        ]
      : []),
    ...(hasPlayer
      ? [
          "execute store result score player ylmcl run clear BackupProbe minecraft:diamond 0",
          "execute if score player ylmcl matches " +
            (after ? 1 : 0) +
            " run say PLAYER_OK",
          "data get entity BackupProbe Dimension",
        ]
      : []),
  );
  for (const token of [
    "CHEST_OK",
    "DIM_OK",
    ...(modDir ? ["MACHINE_OK"] : []),
    ...(hasPlayer ? ["PLAYER_OK"] : []),
  ])
    assert.ok(log.includes(token), log);
  if (modDir) assert.match(log, after ? /Speed: 0\.0f/ : /Speed: 16\.0f/);
  if (hasPlayer)
    assert.ok(
      log.includes(after ? '"minecraft:the_nether"' : '"minecraft:overworld"'),
      log,
    );
  return log;
}
async function roundtrip() {
  await start("live");
  await commands("forceload add 0 0", nether + "forceload add 0 0");
  await until(async () =>
    (
      await commands(
        "execute if loaded " + chest + " run say OVER_LOADED",
        nether + "execute if loaded " + chest + " run say NETHER_LOADED",
      )
    ).match(/OVER_LOADED[\s\S]*NETHER_LOADED/),
  );
  await commands(
    "scoreboard objectives add ylmcl dummy",
    "setblock " + chest + " minecraft:chest",
    "item replace block " + chest + " container.0 with minecraft:diamond 1",
    nether + "setblock " + chest + " minecraft:gold_block",
    ...(modDir
      ? [
          "setblock 1 100 0 create:creative_motor[facing=east]",
          "setblock 2 100 0 create:shaft[axis=x]",
        ]
      : []),
  );
  await observe(false);
  const sentinel = path.join(run, "must-survive"),
    redirect = path.join(server.dir, "world", "probe-junction");
  await fs.mkdir(sentinel);
  await fs.writeFile(path.join(sentinel, "canary"), "untouched");
  await fs.symlink(sentinel, redirect, "junction");
  await assert.rejects(point(), /Redirected|Non-regular/);
  assert.equal(
    await fs.readFile(path.join(sentinel, "canary"), "utf8"),
    "untouched",
  );
  assert.ok((await fs.lstat(redirect)).isSymbolicLink());
  await fs.unlink(redirect);
  const before = await point();
  await commands(
    "item replace block " + chest + " container.0 with air",
    ...(modDir ? ["setblock 1 100 0 air"] : []),
    ...(hasPlayer
      ? [
          "give BackupProbe minecraft:diamond 1",
          nether + "tp BackupProbe 2 105 2",
        ]
      : []),
    nether + "setblock " + chest + " minecraft:iron_block",
  );
  await observe(true);
  const after = await point();
  if (clientPid) {
    await commands("kick BackupProbe snapshot-boundary");
    await until(() => server.log.includes("BackupProbe left the game"));
    closeClient();
  }
  if (bot) {
    bot.end();
    bot = null;
    await until(() => server.log.includes("BackupProbe left the game"));
  }
  // Intentionally ingest only AFTER further writes and player logout.
  await assert.rejects(rpc("ingestForgePoint", { requestId: uuid() }));
  assert.deepEqual((await rpc("worldPoints")).points, []);
  for (const p of [before, after]) {
    p.hashes = await hashes(p.ready);
    const req = { requestId: p.id };
    const row = await rpc("ingestForgePoint", req);
    assert.equal(row.stagingRetained, false);
    await assert.rejects(fs.access(p.ready), { code: "ENOENT" });
    assert.deepEqual(await rpc("ingestForgePoint", req), row);
    results.push({
      id: p.id,
      files: Object.keys(p.hashes).length,
      logicalBytes: row.logicalBytes,
      addedPackedBytes: row.addedPackedBytes,
    });
  }
  const series = [];
  for (let i = 0; i < 4; i++) {
    const p = await point();
    const row = await rpc("ingestForgePoint", { requestId: p.id });
    assert.equal(row.stagingRetained, false);
    series.push({
      id: p.id,
      logicalBytes: row.logicalBytes,
      addedPackedBytes: row.addedPackedBytes,
    });
  }
  const listing = await rpc("worldPoints");
  assert.equal(listing.points.length, 6);
  await fs.writeFile(
    path.join(run, "series.json"),
    JSON.stringify(
      { series, repositoryBytes: listing.repositoryBytes },
      null,
      2,
    ),
  );
  await stop();
  for (const [i, p] of [before, after].entries()) {
    const dest = path.join(run, "restore-" + i);
    await rpc("restoreWorldPoint", {
      requestId: uuid(),
      destination: dest,
      point: p.id,
    });
    assert.deepEqual(await hashes(dest), p.hashes);
    await start("boot-" + i, dest);
    results[i].readback = await observe(i === 1);
    await stop();
  }
  await fs.writeFile(
    path.join(run, "results.json"),
    JSON.stringify(results, null, 2),
  );
  console.log(
    "Both restored points verified:",
    results.map((r) => r.id),
  );
}

// Vary read volume without pretending that random padding is explored terrain.
async function measureScale() {
  assert.ok(modDir && !clientFixture);
  await start("live");
  const pad = path.join(server.dir, "world", "probe-padding.bin");
  const file = await fs.open(pad, "wx");
  const buffer = Buffer.alloc(1024 * 1024);
  let written = 0;
  const rows = [];
  try {
    for (const mib of [0, 256, 256, 1024]) {
      while (written < mib) {
        randomFillSync(buffer);
        await file.writeFile(buffer);
        written++;
      }
      await file.sync();
      const offset = server.log.length;
      let p;
      try {
        p = await point();
      } catch (error) {
        if (!error.message.includes("Capture pause budget exceeded"))
          throw error;
        rows.push({ mib, declined: true });
        continue;
      }
      const t = Date.now();
      const row = await rpc("ingestForgePoint", { requestId: p.id });
      const receipt = server.log
        .slice(offset)
        .match(
          new RegExp(
            "YLMCL capture " + p.id + " ready; save \\+ copy (\\d+) ms",
          ),
        );
      assert.ok(receipt);
      assert.equal(row.stagingRetained, false);
      rows.push({
        mib,
        holdMs: Number(receipt[1]),
        ingestMs: Date.now() - t,
        addedPackedBytes: row.addedPackedBytes,
      });
    }
  } finally {
    await file.close();
  }
  await fs.unlink(pad);
  const small = await point();
  await rpc("ingestForgePoint", { requestId: small.id });
  assert.equal(
    (await rpc("worldPoints")).points.length,
    rows.filter((r) => !r.declined).length + 1,
  );
  await fs.writeFile(
    path.join(run, "scale.json"),
    JSON.stringify(rows, null, 2),
  );
  console.log(rows);
}
try {
  if (process.env.YLMCL_FORGE_QA_SCALE === "1") await measureScale();
  else await roundtrip();
} finally {
  await stop();
}
