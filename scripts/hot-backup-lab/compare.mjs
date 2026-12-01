import fs from "node:fs/promises";
import path from "node:path";
import net from "node:net";
import { createRequire } from "node:module";
import { spawn, execFile } from "node:child_process";
import { promisify } from "node:util";
import { randomUUID, randomBytes } from "node:crypto";
import assert from "node:assert/strict";
import { listen, shadowPath, sleep } from "./vss-client.mjs";
const [scratch, source, java, testExecutable] = process.argv.slice(2);
if (
  ![scratch, source, java, testExecutable].every((x) => x && path.isAbsolute(x))
)
  throw Error(
    "Expected absolute scratch, prepared Paper fixture, java.exe and test executable paths",
  );
const root = path.resolve(scratch),
  src = path.resolve(source),
  engine = path.resolve(testExecutable);
assert.equal(
  (await fs.readFile(path.join(src, "eula.txt"), "utf8")).trim(),
  "eula=true",
  "supply an already-configured QA fixture",
);
const run = promisify(execFile),
  mc = createRequire(path.join(root, "package.json"))("minecraft-protocol"),
  base = await fs.mkdtemp(path.join(root, "bench-")),
  live = path.join(base, "server");
const runId = randomUUID().replaceAll("-", "");
const bridge = process.argv.includes("--normal") ? null : await listen(runId);
const admin = (op) => bridge.command(op);
if (bridge)
  console.log(
    "Administrator probe arguments: -Volume",
    path.parse(base).root.slice(0, 2),
    "-RunId",
    runId,
  );
const only = process.argv.includes("--normal") ? ["normal"] : ["normal", "vss"];
let current, bot;
const results = [],
  checks = [];
async function prepare(dir, worldsFrom) {
  await fs.mkdir(dir, { recursive: true });
  for (const f of ["versions", "cache", "libraries", "paper.jar", "eula.txt"])
    await fs.cp(path.join(src, f), path.join(dir, f), { recursive: true });
  for (const w of ["world", "world_the_end", "world_nether"])
    await fs.cp(path.join(worldsFrom, w), path.join(dir, w), {
      recursive: true,
      filter: (p) => path.basename(p) !== "session.lock",
    });
  await fs.mkdir(path.join(dir, "plugins"), { recursive: true });
  await fs.cp(
    path.join(src, "plugins/.paper-remapped/remap-classpath"),
    path.join(dir, "plugins/.paper-remapped/remap-classpath"),
    { recursive: true },
  );
  await fs.copyFile(
    path.join(root, "HotProbe.jar"),
    path.join(dir, "plugins/HotProbe.jar"),
  );
}
async function start(dir) {
  const sock = net.createServer();
  await new Promise((r) => sock.listen(0, "127.0.0.1", r));
  const port = sock.address().port;
  await new Promise((r) => sock.close(r));
  await fs.writeFile(
    path.join(dir, "server.properties"),
    "server-ip=127.0.0.1\nserver-port=" +
      port +
      "\nonline-mode=false\nenforce-secure-profile=false\nenable-rcon=false\nenable-query=false\nview-distance=2\nsimulation-distance=3\nspawn-protection=0\n",
  );
  const proc = spawn(
    java,
    [
      "-XX:ActiveProcessorCount=4",
      "-XX:+UseSerialGC",
      "-XX:TieredStopAtLevel=1",
      "-Xms128M",
      "-Xmx512M",
      "-jar",
      "paper.jar",
      "--nogui",
    ],
    { cwd: dir, windowsHide: true },
  );
  const s = {
    dir,
    port,
    proc,
    log: "",
    closed: new Promise((r) => proc.once("exit", r)),
  };
  current = s;
  function add(d) {
    s.log += d.toString();
  }
  proc.stdout.on("data", add);
  proc.stderr.on("data", add);
  await until(s, /Done \([^\n]+\)!/, 0, 100000);
  await join(s);
}
async function until(s, pattern, offset, timeout = 10000) {
  const t = Date.now();
  while (Date.now() - t < timeout) {
    const m = s.log.slice(offset).match(pattern);
    if (m) return m[0];
    if (s.proc.exitCode != null) break;
    await sleep(10);
  }
  throw Error("waiting " + pattern + "; " + s.log.slice(-800));
}
async function cmd(line, re) {
  const s = current,
    offset = s.log.length;
  s.proc.stdin.write(line + "\n");
  return until(s, re, offset);
}
async function join(s) {
  const pos = s.log.length;
  bot = mc.createClient({
    host: "127.0.0.1",
    port: s.port,
    username: "BackupProbe",
    auth: "offline",
    version: "1.21.1",
  });
  bot.on("error", (e) => console.log("client:", e.message));
  bot.on("position", (p) => {
    if (p.teleportId != null)
      bot.write("teleport_confirm", { teleportId: p.teleportId });
  });
  await until(s, /BackupProbe joined the game/, pos, 25000);
}
async function leave() {
  const s = current,
    o = s.log.length;
  bot?.end("test logout");
  bot = null;
  await until(s, /BackupProbe left the game/, o);
}
async function stop() {
  if (!current) return;
  const s = current;
  bot?.end();
  bot = null;
  if (s.proc.exitCode == null) {
    s.proc.stdin.write("stop\n");
    const timeout = setTimeout(() => s.proc.kill(), 25000);
    await s.closed;
    clearTimeout(timeout);
  }
  await fs.writeFile(path.join(s.dir, "lab-console.log"), s.log);
  current = null;
}
async function engineOp(data, extra) {
  const id = randomUUID().replaceAll("-", ""),
    job = path.join(base, "job-" + id + ".json"),
    reply = job + ".out";
  await fs.writeFile(
    job,
    JSON.stringify({ repository: data, reply, requestId: id, ...extra }),
  );
  await run(
    engine,
    [
      "--exact",
      "worldpoints::tests::coordinated_online_lab",
      "--ignored",
      "--nocapture",
    ],
    {
      env: { ...process.env, YLMCL_HOT_LAB_JOB: job, RAYON_NUM_THREADS: "4" },
      windowsHide: true,
      timeout: 95000,
    },
  );
  return JSON.parse(await fs.readFile(reply, "utf8"));
}
async function persist() {
  await fs.writeFile(
    path.join(base, "metrics.json"),
    JSON.stringify({ base, results, checks }, null, 2),
  );
}
async function observe(size, mode, round, check = false) {
  const repo = path.join(
      base,
      check ? "check-" + mode : size + "-" + mode + "-" + Math.floor(round / 2),
    ),
    cold = round % 2 === 0;
  await cmd("hotprobe arm", /LAB_OK arm/);
  await sleep(350);
  await cmd("hotprobe dump", /LAB_OK dump/);
  const t0 = Date.now();
  let off = false,
    shadow = null,
    point,
    flushMs,
    pauseMs,
    workMs,
    usage,
    cutMs,
    totalMs;
  try {
    if (mode === "baseline") {
      await sleep(1400);
    } else {
      const b = Date.now();
      await cmd("minecraft:save-off", /Automatic saving is now disabled/);
      off = true;
      const f = Date.now();
      await cmd("minecraft:save-all flush", /Saved the game/);
      flushMs = Date.now() - f;
      let source = live;
      if (mode === "vss") {
        const c = Date.now();
        shadow = await admin("make");
        cutMs = Date.now() - c;
        source = shadowPath(shadow.device, live);
        await cmd("minecraft:save-on", /Automatic saving is now enabled/);
        off = false;
        pauseMs = Date.now() - b;
      }
      if (check) {
        await cmd("hotprobe take", /LAB_OK take/);
        await leave();
      }
      const e = Date.now();
      point = await engineOp(repo, { source });
      workMs = Date.now() - e;
      if (off) {
        await cmd("minecraft:save-on", /Automatic saving is now enabled/);
        off = false;
        pauseMs = Date.now() - b;
      }
      totalMs = Date.now() - b;
      if (shadow) {
        usage = await admin("usage");
        await admin("drop");
        shadow = null;
      }
    }
  } finally {
    if (off)
      await cmd(
        "minecraft:save-on",
        /Automatic saving is now enabled|Saving is already turned on/,
      );
    if (shadow) await admin("drop");
  }
  const end = Date.now();
  await sleep(200);
  await cmd("hotprobe dump", /LAB_OK dump/);
  const rows = (await fs.readFile(path.join(live, "lab-ticks.csv"), "utf8"))
    .trim()
    .split("\n")
    .map((l) => l.split(",").map(Number))
    .filter((r) => r[0] >= t0 && r[0] <= end + 100);
  assert.ok(rows.length > 0);
  const ms = rows.map((r) => r[1]).sort((a, b) => a - b);
  const row = {
    size,
    mode,
    round,
    cold,
    check,
    flushMs,
    cutMs,
    pauseMs,
    workMs,
    totalMs,
    observedTicks: ms.length,
    maxTickMs: ms.at(-1),
    p95TickMs: ms[Math.floor((ms.length - 1) * 0.95)],
    slowTicks: ms.filter((x) => x > 50).length,
    usage,
    point: point?.id,
    repo,
  };
  results.push(row);
  console.log(JSON.stringify(row));
  await persist();
  if (check) await join(current);
  return row;
}
try {
  console.log("RUN", base);
  await prepare(live, src);
  await start(live);
  await cmd("hotprobe arm", /LAB_OK arm/);
  await sleep(3000);
  // Exercise a real engine error separately from all performance samples.
  await cmd("minecraft:save-off", /Automatic saving is now disabled/);
  try {
    await cmd("minecraft:save-all flush", /Saved the game/);
    await assert.rejects(
      engineOp(path.join(base, "failure-repo"), {
        source: path.join(base, "absent-world"),
      }),
    );
  } finally {
    await cmd("minecraft:save-on", /Automatic saving is now enabled/);
  }
  console.log(
    "PASS engine failure: Paper acknowledged resuming automatic saves",
  );
  for (const size of process.argv.includes("--smoke")
    ? ["small"]
    : ["small", "padded"]) {
    if (size === "padded") {
      const folder = path.join(live, "world", "lab-payload");
      await fs.mkdir(folder);
      for (let i = 0; i < 32; i++)
        await fs.writeFile(
          path.join(folder, i + ".bin"),
          randomBytes(8 * 1024 * 1024),
        );
    }
    for (
      let round = 0;
      round < (process.argv.includes("--smoke") ? 1 : 4);
      round++
    ) {
      if (size === "padded" && round % 2) {
        const h = await fs.open(
          path.join(live, "world", "lab-payload", "0.bin"),
          "r+",
        );
        await h.write(randomBytes(4096), 0, 4096, 32768);
        await h.close();
      }
      await observe(size, "baseline", round);
      for (const mode of round === 1 || round === 2
        ? [...only].reverse()
        : only)
        await observe(size, mode, round);
    }
  }
  const checkrows = [];
  for (const mode of only)
    checkrows.push(
      await observe(
        process.argv.includes("--smoke") ? "small" : "padded",
        mode,
        0,
        true,
      ),
    );
  await stop();
  for (const r of checkrows) {
    const dest = path.join(base, "restored-" + r.mode);
    await engineOp(r.repo, { restore: dest, point: r.point });
    const reboot = path.join(base, "boot-" + r.mode);
    await prepare(reboot, dest);
    await start(reboot);
    const owner = await cmd("hotprobe read", /LAB_OWNER chest=\d+ player=\d+/);
    checks.push({
      mode: r.mode,
      owner,
      expected: "LAB_OWNER chest=1 player=0",
    });
    console.log("RESTORE", r.mode, owner);
    await stop();
    await persist();
  }
} finally {
  bridge?.close();
  await stop().catch(console.error);
  await persist();
}
