// Uses a previously accepted, local test server runtime. The real JVM runs
// directly, without the launcher or suite, and binds only to loopback.
import assert from "node:assert/strict";
import { execFile, spawn } from "node:child_process";
import fs from "node:fs/promises";
import net from "node:net";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { setTimeout as delay } from "node:timers/promises";
import { promisify } from "node:util";

const [suite, restic, parent, world, fabric, java, eula] = process.argv.slice(2);
if (![suite, restic, parent, world, fabric, java, eula].every((p) => p && path.isAbsolute(p)))
  throw Error("Use absolute paths: suite restic scratch world Fabric-1.20.1-directory Java17 existing-test-eula");
assert.equal((await fs.readFile(eula, "utf8")).trim(), "eula=true", "reuse only the already accepted test fixture");
const run = await fs.mkdtemp(path.join(parent, "native-fabric-"));
const before = path.join(run, "before");
const after = path.join(run, "after");
const marker = "YLMCL_RESTORED_WORLD_MARKER_" + path.basename(run);

async function withWorld(root, source, verify) {
  await fs.mkdir(root);
  for (const name of ["fabric-server-launch.jar", "server.jar", "libraries"])
    await fs.cp(path.join(fabric, name), path.join(root, name), { recursive: true });
  await fs.copyFile(eula, path.join(root, "eula.txt"));
  await fs.cp(source, path.join(root, "world"), {
    recursive: true, filter: (p) => path.basename(p) !== "session.lock",
  });
  let madeWritable = 0;
  if (verify && process.platform === "win32") {
    // Some rustic snapshots reopened by restic on Windows get a read-only
    // attribute. This is an acceptance copy, never the repository or source.
    async function writableCopy(dir) {
      for (const entry of await fs.readdir(dir, { withFileTypes: true })) {
        const file = path.join(dir, entry.name);
        if (entry.isDirectory()) await writableCopy(file);
        else if (!entry.isFile()) throw Error("Unexpected special restored path: " + file);
        else if (((await fs.stat(file)).mode & 0o200) === 0) {
          await fs.chmod(file, 0o666);
          madeWritable++;
        }
      }
    }
    await writableCopy(path.join(root, "world"));
  }
  const sock = net.createServer();
  await new Promise((resolve, reject) => sock.once("error", reject).listen(0, "127.0.0.1", resolve));
  const port = sock.address().port;
  await new Promise((resolve) => sock.close(resolve));
  await fs.writeFile(path.join(root, "server.properties"),
    `server-ip=127.0.0.1\nserver-port=${port}\nonline-mode=false\nenable-query=false\nenable-rcon=false\nview-distance=2\nsimulation-distance=3\n`);
  const proc = spawn(java, ["-Xmx1200M", "-XX:ActiveProcessorCount=2", "-jar", "fabric-server-launch.jar", "nogui"],
    { cwd: root, windowsHide: true, stdio: ["pipe", "pipe", "pipe"] });
  let output = "";
  let exit, failure;
  proc.on("error", (e) => { failure = e; });
  proc.on("exit", (code, signal) => { exit = { code, signal }; });
  proc.stdin.on("error", (e) => { failure ??= e; });
  proc.stdout.on("data", (b) => { output += b.toString(); });
  proc.stderr.on("data", (b) => { output += b.toString(); });
  async function until(predicate, limit) {
    const expires = Date.now() + limit;
    while (!predicate()) {
      if (failure) throw failure;
      if (exit || Date.now() >= expires) throw Error(output.slice(-3500));
      await delay(250);
    }
  }
  const line = (s) => proc.stdin.write(s + "\n");
  try {
    await until(() => /Done \(.+\)! For help/.test(output), 90000);
    line("forceload add 0 0");
    const command = () => line("execute if block 0 93 0 minecraft:gold_block run say " + marker);
    // Test both write and read through Minecraft's own command handler; do not
    // elevate JVM readiness or the hash check to a gameplay verdict.
    const expiry = Date.now() + 12000;
    while (!output.includes(marker) && Date.now() < expiry) {
      if (!verify) line("setblock 0 93 0 minecraft:gold_block");
      command();
      await delay(400);
    }
    assert.ok(output.includes("[Server] " + marker), output.slice(-2200));
    line("save-all flush");
    await until(() => output.includes("Saved the game"), 20000);
    assert.doesNotMatch(output, /Failed to store chunk|AccessDeniedException/);
  } finally {
    if (!exit && proc.pid) {
      line("stop");
      const deadline = Date.now() + 20000;
      while (!exit && Date.now() < deadline) await delay(200);
      if (!exit) proc.kill();
    }
    await fs.writeFile(path.join(root, "qa-console.log"), output);
  }
  assert.equal(exit?.code, 0, "Minecraft should stop normally");
  return madeWritable;
}

await withWorld(before, world, false);
const script = fileURLToPath(new URL("./server-history-exit-drill.mjs", import.meta.url));
const cmd = await promisify(execFile)(process.execPath, [script, suite, restic, run, path.join(before, "world")],
  { windowsHide: true, maxBuffer: 4 * 1024 * 1024 });
const independent = JSON.parse(cmd.stdout);
const madeWritable = await withWorld(after, path.join(independent.lab, "receiver", "moving-vault-latest", "world"), true);
const result = { run, marker, game: "Minecraft 1.20.1 / Fabric", sourceVia: "restic + user-held live-vault recovery password", saveOpenedAndMarkerRead: true, madeWritable, independent };
await fs.writeFile(path.join(run, "fabric-readback.json"), JSON.stringify(result, null, 2));
console.log(JSON.stringify(result, null, 2));
