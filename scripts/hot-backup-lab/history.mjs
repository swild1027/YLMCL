// Cross-version acceptance: never give restic access to the live managed vault.
import assert from "node:assert/strict";
import fs from "node:fs/promises";
import path from "node:path";
import { randomUUID } from "node:crypto";
import { promisify } from "node:util";
import { execFile } from "node:child_process";
import { managerRpc } from "../../server-adapters/forge-1.20.1/preview.mjs";

const [scratch, suite, restic, oldSuite] = process.argv.slice(2);
for (const input of [scratch, suite, restic]) assert.ok(path.isAbsolute(input));
const base = await fs.mkdtemp(path.join(scratch, "asset-history-"));
const manager = path.join(base, "manager");
const root = path.join(base, "server");
const team = "world/pokemon";
const ledger = "config/beconomy/user";
const member = "00000000-0000-0000-0000-000000000001.json";
const put = async (file, data) => {
  await fs.mkdir(path.dirname(path.join(root, file)), {recursive:true});
  await fs.writeFile(path.join(root, file), data);
};
await put("world/level.dat", "world");
await put("config/cobblemon/main.json", '{"storageFormat":"nbt"}');
await put("config/beconomy/config.json", '{"localSave":true,"databaseSave":false}');
await put(team + "/original.dat", "team");
await put(ledger + "/" + member, '{"money":41}');
const uid = () => randomUUID().replaceAll("-", "");
const now = managerRpc(suite, manager);
const old = oldSuite ? managerRpc(oldSuite, manager) : now;
const {id} = await old("register", {root});
const point = (await old("createWorldPoint", {id,requestId:uid(),name:"Original"})).id;
const cases = oldSuite ? ["legacy-empty","absent","empty"] : ["absent","empty"];
const checkpoints = new Map();
for (const state of cases) {
  await fs.rm(path.join(root, team), {recursive:true, force:true});
  await fs.rm(path.join(root, ledger), {recursive:true, force:true});
  if (state === "empty") {
    await fs.mkdir(path.join(root, team));
    await fs.mkdir(path.join(root, ledger));
  }
  const requestId = uid();
  const create = state === "legacy-empty" ? old : now;
  await create("applyWorldPoint", {id, requestId, point,
    restoreParts:{world:false, pokemon:true, balance:true}});
  if (oldSuite && state === "legacy-empty") {
    await old("retireManager");
    await new Promise(resolve => setTimeout(resolve, 500));
  }
  checkpoints.set(requestId,state);
  const destination = path.join(base,state);
  await now("restoreWorldPoint", {id,point:requestId,requestId:uid(),destination});
  await now("applyWorldPoint", {id,point:requestId,requestId:uid()});
  for (const dir of [team, ledger]) {
    for (const folder of [destination,root]) {
      if (state === "absent")
        await assert.rejects(fs.stat(path.join(folder, dir)), {code:"ENOENT"});
      else assert.deepEqual(await fs.readdir(path.join(folder, dir)), []);
    }
  }
}
const repo = path.join(base, "export");
const password = randomUUID();
const result = await now("exportWorldHistory", {id, destination:repo,password});
await now("retireManager");
const independent = async (...args) => (await promisify(execFile)(restic,
  ["-r",repo,"--no-cache", ...args],
  {windowsHide:true, env:{...process.env, RESTIC_PASSWORD:password}})).stdout;
await independent("check", "--read-data");
const snaps = JSON.parse(await independent("snapshots","--json"));
assert.equal(snaps.length, result.snapshots);
for (const [key,state] of checkpoints) {
  const members = snaps.filter(s => s.tags.includes("ylmcl-worldpoint:"+key));
  assert.equal(members.length,2);
  assert.ok(members.every(s => s.tags.includes("ylmcl-presence:"+state)));
}
const restored = path.join(base,"independent");
for (const s of snaps.filter(s => s.tags.includes("ylmcl-worldpoint:"+point))) {
  const tag = prefix => s.tags.find(t=>t.startsWith(prefix)).slice(prefix.length);
  const target = tag("ylmcl-target:");
  assert.ok(["world", ledger].includes(target));
  await independent("restore", s.id+":/"+tag("ylmcl-source:"), "--target", path.join(restored,target), "--verify");
}
assert.equal(await fs.readFile(path.join(restored, team, "original.dat"),"utf8"),"team");
assert.equal(await fs.readFile(path.join(restored, ledger, member),"utf8"),'{"money":41}');
console.log("PASS independent history", cases, result.points, result.snapshots);
