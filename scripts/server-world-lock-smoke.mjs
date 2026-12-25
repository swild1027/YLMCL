// A real, unrelated JVM holds a world open. No game files, shell commands,
// credentials or manager state are taken from an actual server.
import assert from "node:assert/strict";
import { execFile, spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { once } from "node:events";
import fs from "node:fs/promises";
import path from "node:path";
import { promisify } from "node:util";
import { setTimeout as wait } from "node:timers/promises";

const [binary, parent, jdk] = process.argv.slice(2);
assert([binary, parent, jdk].every(p => p && path.isAbsolute(p)));
const base = await fs.realpath(parent);
const work = await fs.mkdtemp(path.join(base, "world-lock-"));
const run = promisify(execFile);
const manager = path.join(work, "manager");
const intent = () => ({ requestId: randomUUID() });
async function rpc(op, args = {}) {
  const request = run(binary, ["request", manager], { windowsHide: true, timeout: 15000 });
  request.child.stdin.end(JSON.stringify({ protocol: 1, op, ...args }));
  const { value, error } = JSON.parse((await request).stdout);
  if (error) throw Error(error);
  return value;
}
async function whileLocked(lock, action) {
  const jvm = spawn(path.join(jdk, "bin/java.exe"), ["-cp", work, "WorldLock", lock],
    { cwd: work, windowsHide: true, timeout: 30000 });
  const ended = once(jvm, "close");
  try {
    const first = await Promise.race([once(jvm.stdout, "data"), ended]);
    assert.equal(first[0].toString().trim(), "locked");
    await action();
    assert.equal(jvm.exitCode, null);
  } finally {
    jvm.stdin.end();
    assert.equal((await ended)[0], 0);
  }
}

try {
  const src = path.join(work, "WorldLock.java");
  await fs.writeFile(src, [
    "import java.nio.channels.*; import java.nio.file.*;",
    "public class WorldLock { public static void main(String[] args) throws Exception {",
    "  try(FileChannel channel=FileChannel.open(Path.of(args[0]), StandardOpenOption.WRITE);",
    "      FileLock lock=channel.lock()) {",
    '    System.out.println("locked"); System.in.read();',
    "  }",
    "}}"
  ].join("\n"));
  await run(path.join(jdk, "bin/javac.exe"), [src], { windowsHide: true });
  const checks = [];
  for (const child of ["", "server", "游戏 正式服"]) {
    const root = path.join(work, child || "direct");
    const world = path.join(root, child, "world");
    const marker = path.join(world, "session.lock");
    await fs.mkdir(path.join(world, "region"), {recursive: true});
    await fs.writeFile(path.join(root,"server.properties"),"motd=isolated\n");
    await fs.writeFile(path.join(world,"level.dat"),"generation-1");
    await fs.writeFile(path.join(world,"region/r.0.0.mca"),"chunk-1");
    await fs.writeFile(marker,"original lock");
    const {id} = await rpc("register", {root});
    const backUp = () => rpc("backup",{id,...intent()});
    const good = await backUp();
    await whileLocked(marker, async () => {
      const {state}=await rpc("status",{id});
      assert.equal(state,"stopped"); // no JVM launched by this manager
      const blocked=await backUp().then(()=>false,e=>/世界.*(使用|占用)/.test(e.message));
      const history=await rpc("backups",{id});
      checks.push({root:child||"direct",blocked,unchanged:history.length===1 && history[0].id===good.id});
    });
    assert.equal(await fs.readFile(marker,"utf8"),"original lock");
    const saved=await backUp();
    const restored=path.join(work,"restored-"+(child||"direct"));
    await rpc("restore",{id,backupId:saved.id,destination:restored,...intent()});
    const copy=path.join(restored,child,"world");
    assert.equal(await fs.readFile(path.join(copy,"level.dat"),"utf8"),"generation-1");
    assert.equal(await fs.readFile(path.join(copy,"region/r.0.0.mca"),"utf8"),"chunk-1");
    await assert.rejects(fs.stat(path.join(copy,"session.lock")),{code:"ENOENT"});
  }
  console.log(JSON.stringify(checks));
  assert(checks.every(x=>x.blocked && x.unchanged));
  console.log("PASS direct and nested Java world locks, history, offline restore");
} finally {
  await rpc("retireManager").catch(()=>{});
  await wait(450);
  if (path.dirname(work) === base && (await fs.realpath(work)) === work) {
    await fs.rm(work,{recursive:true,maxRetries:4});
  }
}
