// Windows process/pipe/backup regression. The test JAR is a console fixture.
import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { randomUUID } from "node:crypto";
import fs from "node:fs/promises";
import path from "node:path";
import { promisify } from "node:util";

const [binary, parentDirectory, jdk] = process.argv.slice(2);
if (![binary, parentDirectory, jdk].every((x) => x && path.isAbsolute(x))) {
  throw Error(
    "Usage: node scripts/server-suite-smoke.mjs <suite.exe> <existing scratch parent> <JDK with javac and jar>",
  );
}
const run = promisify(execFile);
const scratch = await fs.mkdtemp(path.join(parentDirectory, "suite-test-"));
const data = path.join(scratch, "manager"),
  root = path.join(scratch, "中文测试服"),
  restored = path.join(scratch, "恢复副本");
const java = path.join(jdk, "bin", "java.exe");
const jar = "server.jar";
let id;
async function rpc(op, args = {}, home = data) {
  const child = run(binary, ["request", home], {
    windowsHide: true,
    maxBuffer: 16 * 1024 * 1024,
  });
  child.child.stdin.end(JSON.stringify({ protocol: 1, op, id, ...args }));
  const result = JSON.parse((await child).stdout);
  if (result.error) throw Error(result.error);
  return result.value;
}
const intent = () => ({ requestId: randomUUID() });
const launch = () => rpc("start", { ...intent(), java, jar });
async function waitFor(op, predicate) {
  for (let n = 0; n < 200; n++) {
    const v = await rpc(op);
    if (predicate(v)) return v;
    await new Promise((r) => setTimeout(r, 100));
  }
  throw Error("Timed out: " + op);
}
await fs.mkdir(root);
const source = path.join(scratch, "ServerFixture.java");
await fs.writeFile(
  source,
  [
    "import java.io.*; import java.nio.file.*;",
    "public class ServerFixture { public static void main(String[] args) throws Exception {",
    'if(Files.readString(Path.of("server.properties")).contains("motd=fixture-early-exit"))System.exit(7);',
    'Path world=Path.of("world"); Files.createDirectories(world);',
    'try(var session=new RandomAccessFile(world.resolve("session.lock").toFile(),"rw");var lock=session.getChannel().lock()){',
    'Path level=world.resolve("level.dat"); if(!Files.exists(level))Files.writeString(level,"initial");',
    'System.out.println("Done (0.1s)! For help, type help");',
    "var reader=new BufferedReader(new InputStreamReader(System.in)); String line;",
    'while((line=reader.readLine())!=null){if(line.equals("stop"))break;',
    'if(line.startsWith("store ")) Files.writeString(level,line.substring(6));System.out.println("Received "+line);}',
    "}}}",
  ].join("\n"),
);
await run(path.join(jdk, "bin", "javac.exe"), ["-encoding", "UTF-8", source], {
  windowsHide: true,
});
await run(
  path.join(jdk, "bin", "jar.exe"),
  [
    "cfe",
    path.join(root, jar),
    "ServerFixture",
    "-C",
    scratch,
    "ServerFixture.class",
  ],
  { windowsHide: true },
);
await fs.writeFile(path.join(root, "server.properties"), "motd=before\n");
async function plugin(name, version, dependencies = []) {
  const dir = await fs.mkdtemp(path.join(scratch, "jar-")),
    out = path.join(dir, name + ".jar");
  await fs.writeFile(
    path.join(dir, "plugin.yml"),
    [
      "name: " + name,
      "main: qa.Test",
      "version: '" + version + "'",
      "depend: " + JSON.stringify(dependencies),
    ].join("\n"),
  );
  await run(
    path.join(jdk, "bin", "jar.exe"),
    ["cf", out, "-C", dir, "plugin.yml"],
    { windowsHide: true },
  );
  return out;
}
try {
  assert.equal((await rpc("hello")).protocol, 1);
  assert.equal((await rpc("inspect", { root })).name, "中文测试服");
  id = (await rpc("register", { root })).id;
  assert.equal((await rpc("register", { root: path.join(root, ".") })).id, id);
  assert.equal((await rpc("list")).length, 1);
  const { pid } = await launch();
  assert.equal(
    (await waitFor("status", (s) => s.state === "running")).pid,
    pid,
  );
  const readPermission = {
    player: "TestPlayer",
    world: "world",
    permission: "duty.test",
  };
  assert.equal(
    (await rpc("permissions", readPermission)).reason,
    "missing_plugin",
  );
  await assert.rejects(rpc("retireManager"), /还有服务器在运行/);
  assert.equal((await rpc("status")).pid, pid);
  await assert.rejects(rpc("backup", intent()), /当前运行状态冲突/);
  const other = path.join(scratch, "other");
  await rpc("register", { root }, other);
  await assert.rejects(
    rpc("start", { ...intent(), java, jar }, other),
    /其他管理进程/,
  );
  await rpc("command", { line: "store diamond:37" });
  await waitFor("logs", (lines) => lines.includes("Received store diamond:37"));
  const target = "server.properties",
    cfg = await rpc("config", { target });
  await rpc("stageConfig", {
    target,
    text: "motd=after\n",
    baseline: cfg.baseline,
  });
  const first = await plugin("Example", "1", ["Core"]);
  await rpc("stage", { jar: first });
  let plan = await rpc("pending");
  await assert.rejects(
    rpc("maintain", { ...intent(), java, jar, revision: plan.revision }),
    /缺少必需依赖/,
  );
  assert.equal((await rpc("status")).pid, pid);
  await rpc("stage", { jar: await plugin("Core", "1") });
  await assert.rejects(
    rpc("maintain", { ...intent(), java, jar, revision: plan.revision }),
    /草稿已改变/,
  );
  plan = await rpc("pending");
  await fs.writeFile(path.join(root, target), "motd=external\n");
  await assert.rejects(
    rpc("maintain", { ...intent(), java, jar, revision: plan.revision }),
    /已被修改/,
  );
  assert.equal((await rpc("status")).pid, pid);
  await fs.writeFile(path.join(root, target), cfg.text);
  await rpc("saveTemplate", { name: "例行更新" });
  assert.deepEqual(await rpc("templates"), ["例行更新"]);
  await assert.rejects(rpc("loadTemplate", { name: "例行更新" }), /当前草稿/);
  for (const item of plan.changes)
    await rpc("discard", { target: item.target });
  await rpc("loadTemplate", { name: "例行更新" });
  const restoredPlan = await rpc("pending");
  assert.deepEqual(restoredPlan.changes, plan.changes);
  assert.notEqual(restoredPlan.revision, plan.revision);
  await assert.rejects(
    rpc("maintain", { ...intent(), java, jar, revision: plan.revision }),
    /草稿已改变/,
  );
  plan = restoredPlan;
  const diag = await rpc("diagnose");
  assert.ok(diag.workingSetBytes > 0);
  assert.equal(diag.status.pid, pid);
  const apply = { ...intent(), java, jar, revision: plan.revision };
  const status = await rpc("maintain", apply);
  assert.equal(status.state, "running");
  assert.notEqual(status.pid, pid);
  assert.deepEqual(await rpc("maintain", apply), status);
  assert.equal((await rpc("pending")).changes.length, 0);
  assert.equal((await rpc("plugins")).length, 2);
  assert.equal(
    await fs.readFile(path.join(root, target), "utf8"),
    "motd=after\n",
  );
  await rpc("stage", { jar: await plugin("Example", "2", ["Core"]) });
  plan = await rpc("pending");
  await rpc("maintain", { ...intent(), java, jar, revision: plan.revision });
  assert.equal(
    (await rpc("plugins")).find((p) => p.name === "Example").version,
    "2",
  );
  await rpc("disable", { target: "Example.jar" });
  plan = await rpc("pending");
  await rpc("maintain", { ...intent(), java, jar, revision: plan.revision });
  assert.equal((await rpc("plugins")).length, 1);
  await rpc("stop", intent());
  const save = intent(),
    backup = await rpc("backup", save);
  assert.deepEqual(await rpc("backup", save), backup);
  await assert.rejects(
    rpc("restore", {
      ...intent(),
      backupId: backup.id,
      destination: path.join(root, "nested"),
    }),
    /重叠/,
  );
  await rpc("restore", {
    ...intent(),
    backupId: backup.id,
    destination: restored,
  });
  assert.equal(
    await fs.readFile(path.join(restored, "world", "level.dat"), "utf8"),
    "diamond:37",
  );
  const originalId = id;
  const copy = await rpc("clone", {
    ...intent(),
    backupId: backup.id,
    destination: path.join(scratch, "独立测试服"),
    port: 25862,
  });
  assert.equal((await rpc("details", { id: copy.id })).port, 25862);
  await assert.rejects(
    rpc("start", { id: copy.id, ...intent(), java, jar }),
    /隔离/,
  );
  await rpc("start", {
    id: copy.id,
    ...intent(),
    java,
    jar,
    reviewedExternal: true,
  });
  await launch();
  await rpc("command", { line: "store production:49" });
  await waitFor("logs", (l) => l.includes("Received store production:49"));
  const patch = await plugin("Core", "3");
  await fs.copyFile(patch, path.join(copy.root, "plugins", "Core.jar"));
  await rpc("promote", {
    ...intent(),
    cloneId: copy.id,
    target: "plugins/Core.jar",
  });
  plan = await rpc("pending");
  await rpc("schedule", {
    ...intent(),
    java,
    jar,
    revision: plan.revision,
    at: Math.floor(Date.now() / 1000) + 2,
  });
  await waitFor("scheduleInfo", (s) => s.state === "done");
  assert.equal(
    (await rpc("plugins")).find((p) => p.name === "Core").version,
    "3",
  );
  assert.equal(
    await fs.readFile(path.join(root, "world", "level.dat"), "utf8"),
    "production:49",
  );
  assert.equal(
    await fs.readFile(path.join(copy.root, "world", "level.dat"), "utf8"),
    "diamond:37",
  );
  await rpc("stop", { id: copy.id, ...intent() });
  await rpc("stop", intent());
  const payload = path.join(
    data,
    "servers",
    id,
    "backups",
    backup.id,
    "files",
    "world",
    "level.dat",
  );
  await fs.writeFile(payload, "corrupted fixture");
  const verified = await rpc("verifyBackup", { backupId: backup.id });
  assert.ok(
    verified.issues.some(
      (i) => i.reason === "changed" && i.path.endsWith("level.dat"),
    ),
  );
  const bad = path.join(scratch, "rejected");
  await assert.rejects(
    rpc("restore", { ...intent(), backupId: backup.id, destination: bad }),
    /校验失败/,
  );
  await assert.rejects(fs.stat(bad), { code: "ENOENT" });
  id = (await rpc("register", { root: restored })).id;
  assert.notEqual(id, originalId);
  await launch();
  await waitFor("status", (s) => s.state === "running");
  await rpc("stop", intent());
  assert.ok(
    (await rpc("history", { id: originalId })).some(
      (e) => e.op === "maintain" && e.success === false,
    ),
  );
  const prefs = await rpc("preferences");
  prefs.order.reverse();
  prefs.showWorlds = false;
  await rpc("savePreferences", { preferences: prefs });
  assert.deepEqual((await rpc("preferences")).order, prefs.order);
  assert.notDeepEqual(
    (await rpc("preferences", { id: originalId })).order,
    prefs.order,
  );
  assert.equal((await rpc("diagnose")).hasBaseline, true);
  const report = path.join(scratch, "handoff.txt");
  await rpc("note", { text: "回归备注" });
  await rpc("handoff", { destination: report });
  assert.match(await fs.readFile(report, "utf8"), /回归备注/);
  await assert.rejects(rpc("handoff", { destination: report }), /已存在/);
  const draft = await rpc("config", { target: "server.properties" });
  await rpc("stageConfig", {
    target: "server.properties",
    baseline: draft.baseline,
    text: "motd=retire check\n",
  });
  await rpc("schedule", {
    ...intent(),
    java,
    jar,
    revision: (await rpc("pending")).revision,
    at: Math.floor(Date.now() / 1000) + 3600,
  });
  await assert.rejects(rpc("retireManager"), /待执行的维护计划/);
  const scheduled = await rpc("scheduleInfo");
  assert.equal(scheduled.state, "waiting");
  await rpc("cancelSchedule", { scheduledRequest: scheduled.request.requestId });
  // This is a fresh registration of a restored fixture, with no vault yet.
  const unusable = path.join(data, "servers", id, "backups");
  await fs.writeFile(
    unusable,
    "fixture simulating an unavailable backup destination",
    { flag: "wx" },
  );
  await launch();
  await waitFor("status", (s) => s.state === "running");
  const failed = {
    ...intent(),
    java,
    jar,
    revision: (await rpc("pending")).revision,
  };
  await assert.rejects(rpc("maintain", failed));
  const partial = await rpc("maintenanceRecord", {
    recordId: failed.requestId,
  });
  assert.deepEqual(
    partial.steps.map((s) => s.step),
    ["validated", "notified", "stopped"],
  );
  assert.equal(partial.state, "failed");
  assert.equal((await rpc("status")).state, "stopped");
  assert.equal((await rpc("pending")).changes.length, 1);
  assert.equal(
    await fs.readFile(path.join(restored, "server.properties"), "utf8"),
    draft.text,
  );
  await assert.rejects(rpc("maintain", failed));
  await fs.unlink(unusable);
  await rpc("stageConfig", {
    target: "server.properties",
    baseline: draft.baseline,
    text: "motd=fixture-early-exit\n",
  });
  await rpc("stage", { jar: await plugin("RestartCheck", "1") });
  const restart = {
    ...intent(),
    java,
    jar,
    revision: (await rpc("pending")).revision,
  };
  await launch();
  await waitFor("status", (s) => s.state === "running");
  await assert.rejects(rpc("maintain", restart), /未就绪/);
  const written = await rpc("maintenanceRecord", {
    recordId: restart.requestId,
  });
  assert.equal(written.state, "failed");
  assert.equal(written.steps.at(-1).step, "launched");
  assert.deepEqual(
    written.steps
      .filter((s) => s.step === "onDisk")
      .map((s) => s.detail)
      .sort(),
    ["RestartCheck.jar", "server.properties"],
  );
  const safety = written.steps.find((s) => s.step === "backup").detail;
  assert.equal((await rpc("verifyBackup", { backupId: safety })).issueCount, 0);
  assert.equal((await rpc("pending")).changes.length, 0);
  await fs.access(path.join(restored, "plugins/RestartCheck.jar"));

  const event = { ...intent(), title: "值班交接" };
  const mark = await rpc("saveBookmark", event);
  assert.deepEqual(await rpc("saveBookmark", event), mark);
  await assert.rejects(
    rpc("saveBookmark", { ...event, title: "另一个事件" }),
    /其他请求/,
  );
  const changes = await Promise.allSettled(
    ["甲", "乙"].map((title) =>
      rpc("saveBookmark", {
        ...intent(),
        recordId: mark.id,
        revision: mark.revision,
        title,
      }),
    ),
  );
  assert.equal(changes.filter((c) => c.status === "fulfilled").length, 1);
  assert.equal(
    (await rpc("notebook", { section: "bookmarks" })).items.length,
    1,
  );
  assert.equal(
    (await rpc("notebook", { id: originalId, section: "bookmarks" })).items
      .length,
    0,
  );
  await fs.writeFile(path.join(restored, "server.properties"), draft.text);
  await fs.copyFile(
    await plugin("LuckPerms", "fixture"),
    path.join(restored, "plugins/LuckPerms.jar"),
  );
  await launch();
  await waitFor("status", (s) => s.state === "running");
  assert.equal(
    (await rpc("permissions", readPermission)).reason,
    "missing_bridge",
  );
  await fs.copyFile(
    await plugin("YlmclPermissions", "fixture"),
    path.join(restored, "plugins/YlmclPermissions.jar"),
  );
  const pendingRead = rpc("permissions", readPermission);
  const running = await rpc("status");
  assert.equal(running.state, "running");
  const noReply = await pendingRead;
  assert.equal(noReply.reason, "timeout");
  assert.equal(noReply.serverId, id);
  assert.equal(noReply.generation, running.generation);
  await rpc("stop", intent());
  await rpc("detach");
  assert.ok(!(await rpc("list")).some((s) => s.id === id));
  assert.equal((await rpc("register", { root: restored })).id, id);
  assert.deepEqual((await rpc("preferences")).order, prefs.order);
  console.log(
    JSON.stringify(
      {
        scratch,
        pid,
        restoredInstance: id,
        sourceInstance: originalId,
        fileContents: "diamond:37",
        checks:
          "process ownership, graceful restart, second manager, plugin manifests, preflight, replay, config conflicts, restore, corruption, retirement guards",
      },
      null,
      2,
    ),
  );
} finally {
  if (id) await rpc("stop", intent()).catch(() => {});
}
