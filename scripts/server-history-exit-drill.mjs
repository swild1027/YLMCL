// Verify an isolated export through the real suite protocol and upstream restic.
// Use a disposable, stopped Minecraft world as input. The input is never edited.
import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { createHash, randomBytes, randomUUID } from "node:crypto";
import { createReadStream } from "node:fs";
import fs from "node:fs/promises";
import path from "node:path";
import { promisify } from "node:util";

const [suite, restic, parent, fixture] = process.argv.slice(2);
if (![suite, restic, parent, fixture].every((value) => value && path.isAbsolute(value))) {
  throw new Error("Pass absolute paths: <suite.exe> <restic.exe> <scratch parent> <test world>");
}
const run = promisify(execFile);
const opts = { windowsHide: true, maxBuffer: 8 * 1024 * 1024 };
const lab = await fs.mkdtemp(path.join(parent, "history-exit-"));
const sender = path.join(lab, "sender");
const receiver = path.join(lab, "receiver");
const manager = path.join(sender, "manager");
const server = path.join(sender, "server");
const portable = path.join(receiver, "history");
const continuous = path.join(receiver, "same-vault");
const pointCopy = path.join(receiver, "ordinary-copy");
const intent = () => randomUUID().replaceAll("-", "");
const password = randomBytes(24).toString("hex");
const firstRecoveryPassword = randomBytes(24).toString("hex");
const secondRecoveryPassword = randomBytes(24).toString("hex");
let id;
async function rpc(op, fields = {}) {
  const pending = run(suite, ["request", manager], opts);
  pending.child.stdin.end(JSON.stringify({ protocol: 1, op, id, ...fields }));
  return JSON.parse((await pending).stdout);
}
async function value(op, fields) {
  const reply = await rpc(op, fields);
  assert.ok(!reply.error, `${op}: ${reply.error}`);
  return reply.value;
}
async function inventory(root, relative = "", out = {}) {
  for (const entry of await fs.readdir(path.join(root, relative), { withFileTypes: true })) {
    const key = path.join(relative, entry.name);
    if (entry.isDirectory()) await inventory(root, key, out);
    else if (entry.isFile()) {
      const hash = createHash("sha256");
      for await (const data of createReadStream(path.join(root, key))) hash.update(data);
      out[key] = hash.digest("hex");
    } else throw new Error("Unexpected special file: " + key);
  }
  return out;
}

const env = Object.fromEntries(Object.entries(process.env).filter(([key]) => !/^RESTIC_/i.test(key)));
const fromRepository = (repo, secret, ...args) =>
  run(restic, ["--no-cache", "-r", repo, ...args], {
    ...opts, cwd: receiver, env: { ...env, RESTIC_PASSWORD: secret },
  });
const external = (secret, ...args) => fromRepository(portable, secret, ...args);
const worlds = ["world", "world_nether"];
const ledgerSource = ".ylmcl-beconomy-users";
const ledgerTarget = "config/beconomy/user";
const historical = [];
await fs.mkdir(receiver, { recursive: true });
await fs.mkdir(server, { recursive: true });
assert.equal((await fs.readFile(path.join(fixture, "level.dat"))).readUInt16BE(), 0x1f8b);
for (const world of worlds) {
  await fs.cp(fixture, path.join(server, world), {
    recursive: true,
    filter: async (p) =>
      path.basename(p) !== "session.lock" && !(await fs.lstat(p)).isSymbolicLink(),
  });
}
await fs.mkdir(path.join(server, ledgerTarget), { recursive: true });
await fs.writeFile(path.join(server, "config/beconomy/config.json"), JSON.stringify({
  localSave: true, databaseSave: false,
}));
// A recognized stock configuration permits enrolling/disabling online
// capture. This fixture has no executable server; capture below is offline.
const forgeArgs = "libraries/net/minecraftforge/forge/1.21.1-52.1.0/win_args.txt";
await fs.mkdir(path.dirname(path.join(server, forgeArgs)), { recursive: true });
await fs.writeFile(path.join(server, forgeArgs), "--fml.mcVersion 1.21.1");
await fs.writeFile(path.join(server, "user_jvm_args.txt"), "-Xmx2G\n");
await fs.writeFile(path.join(server, "run.bat"),
  `@echo off\njava @user_jvm_args.txt @${forgeArgs} %*\npause\n`);

try {
  id = (await value("register", { root: server })).id;
  assert.deepEqual((await value("worldHistoryRecoveryKeys")).keys, []);
  const key = await value("addWorldHistoryRecoveryKey", { password: firstRecoveryPassword });
  assert.equal((await value("worldHistoryRecoveryKeys")).keys[0].id, key.id);
  await value("setOnlinePoints", { enabled: true, requestId: intent() });
  assert.equal((await value("onlinePointMode")).enabled, true);
  for (const name of ["开服, 第一天", "更新后", "不再保留的回档点"]) {
    const marker = path.join(server, "world", "migration-drill.txt");
    await fs.writeFile(marker, name);
    await fs.writeFile(path.join(server, ledgerTarget, "11111111-1111-1111-1111-111111111111.json"),
      JSON.stringify({ money: 1 + historical.length }));
    const point = await value("createWorldPoint", { name, requestId: intent() });
    assert.deepEqual(Object.keys(point.worlds).sort(), [...worlds].sort());
    assert.ok(point.ledgerSnapshot);
    const files = {};
    for (const world of worlds) {
      await inventory(server, world, files);
      delete files[path.join(world, "session.lock")];
    }
    await inventory(server, ledgerTarget, files);
    historical.push({ point, files });
  }
  await value("forgetWorldPoint", { point: historical.pop().point.id, requestId: intent() });
  await value("setOnlinePoints", { enabled: false, requestId: intent() });
  assert.equal((await value("onlinePointMode")).enabled, false);
  const rows = await value("worldPoints");
  assert.equal(rows.points.length, 2);
  assert.equal(rows.historyExport, true);
  assert.equal(rows.historyRecoveryKeys, true);
  const sourceVault = path.join(manager, "servers", id, "worldpoints");
  const beforeRotation = await inventory(sourceVault);
  const replacement = await value("addWorldHistoryRecoveryKey", { password: secondRecoveryPassword });
  assert.equal((await value("worldHistoryRecoveryKeys")).keys.length, 2);
  await value("removeWorldHistoryRecoveryKey", { key: key.id });
  assert.equal((await value("worldHistoryRecoveryKeys")).keys[0].id, replacement.id);
  const before = await inventory(sourceVault);
  const withoutKeyFiles = (inventory) => Object.fromEntries(Object.entries(inventory).filter(([key]) => !/^chunks[\\/]keys[\\/]/.test(key)));
  assert.deepEqual(withoutKeyFiles(before), withoutKeyFiles(beforeRotation));
  assert.equal(Object.keys(before).filter((key) => /^chunks[\\/]snapshots[\\/]/.test(key)).length, 9);
  assert.ok((await rpc("exportWorldHistory", { destination: portable, password: "short" })).error);
  const receipt = await value("exportWorldHistory", { destination: portable, password });
  assert.equal(receipt.points, 2);
  assert.equal(receipt.snapshots, 6);
  assert.ok((await rpc("exportWorldHistory", { destination: portable, password })).error);
  assert.deepEqual(await inventory(sourceVault), before);
  // An ordinary directory remains useful even to users who do not want an
  // encrypted historical repository or to install another backup tool.
  await value("restoreWorldPoint", {
    destination: pointCopy, point: historical[0].point.id, requestId: intent(),
  });
  assert.deepEqual(await inventory(pointCopy), historical[0].files);
  const receiptsDir = path.join(manager, "servers", id, "requests");
  for (const file of await fs.readdir(receiptsDir)) {
    if (file.endsWith(".json")) {
      const data = await fs.readFile(path.join(receiptsDir, file), "utf8");
      assert.ok([password, firstRecoveryPassword, secondRecoveryPassword].every((p) => !data.includes(p)));
    }
  }
} finally {
  if (id) await value("retireManager");
}

// Put the producer's state (including the DPAPI file) out of its original
// location. The independent receiver invokes only upstream restic on its copy.
await fs.rename(sender, path.join(lab, "sender-offline"));
assert.deepEqual((await fs.readdir(receiver)).sort(), ["history", "ordinary-copy"]);
// Contrast the independent export with a consistent copy of the continuously
// growing repository. A copy of chunks does not carry the DPAPI master key.
await fs.cp(path.join(lab, "sender-offline", "manager", "servers", id, "worldpoints", "chunks"), continuous, { recursive: true });
assert.ok(!(await fs.readdir(continuous)).includes("repository.key"));
await assert.rejects(fromRepository(continuous, firstRecoveryPassword, "snapshots", "--json"));
await fromRepository(continuous, secondRecoveryPassword, "check", "--read-data");
const liveSnapshots = JSON.parse((await fromRepository(continuous, secondRecoveryPassword, "snapshots", "--json")).stdout);
for (const { point } of historical) {
  assert.ok(liveSnapshots.some((snap) => snap.id === point.worlds.world));
}
const latest = historical.at(-1);
const latestRecovered = path.join(receiver, "moving-vault-latest");
await fromRepository(continuous, secondRecoveryPassword, "restore", `${latest.point.worlds.world}:/world`, "--target", path.join(latestRecovered, "world"), "--verify");
const latestFiles = Object.fromEntries(Object.entries(latest.files).filter(([key]) => key.startsWith("world" + path.sep)));
assert.deepEqual(await inventory(latestRecovered), latestFiles);
assert.ok(!(await fs.readdir(portable)).includes("repository.key"));
assert.match(await fs.readFile(path.join(portable, "RECOVER.txt"), "utf8"), /check --read-data/);
const version = (await run(restic, ["version"], opts)).stdout.trim();
await assert.rejects(external("wrong-disposable-test-password", "snapshots", "--json"));
await external(password, "check", "--read-data");
const snapshots = JSON.parse((await external(password, "snapshots", "--json")).stdout);
assert.equal(snapshots.length, 6);
const report = { version, restoreReadData: [], originalVaultUnchanged: true, historyAvailableWithOnlineCaptureDisabled: true,
  rotatingOnlyChangesKeyFiles: true, currentVaultRestoredWithoutDpapi: Object.keys(latestFiles).length, revokedPasswordRejected: true };
for (const { point, files } of historical) {
  const restored = path.join(receiver, "point-" + point.id);
  await fs.mkdir(restored);
  const members = snapshots.filter((row) => row.tags.includes("ylmcl-worldpoint:" + point.id));
  assert.equal(members.length, worlds.length + 1);
  for (const member of members) {
    assert.ok(member.tags.includes("ylmcl-name:" + point.name));
    const source = member.tags.find((tag) => tag.startsWith("ylmcl-source:"))?.slice(13);
    const target = member.tags.find((tag) => tag.startsWith("ylmcl-target:"))?.slice(13);
    if (source === ledgerSource) assert.equal(target, ledgerTarget);
    else {
      assert.equal(source, target);
      assert.ok(worlds.includes(target));
    }
    await external(password, "restore", `${member.id}:/${source}`, "--target", path.join(restored, target), "--verify");
  }
  assert.deepEqual(await inventory(restored), files);
  report.restoreReadData.push({ point: point.name, worlds: worlds.length, ledger: true, matchingFiles: Object.keys(files).length });
}
await fs.writeFile(path.join(lab, "evidence.json"), JSON.stringify(report, null, 2));
console.log(JSON.stringify({ lab, ...report }, null, 2));
