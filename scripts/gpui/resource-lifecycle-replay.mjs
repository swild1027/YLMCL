// Only the development replay can supply a simulated capacity sample.
import assert from "node:assert/strict";
import { mkdir } from "node:fs/promises";
import { join, resolve } from "node:path";
import { startReplay } from "./agent-client.mjs";

const [binary, output] = process.argv.slice(2);
assert(binary && output, "Pass a ui-replay executable and a new output directory");
const root = resolve(output);
await mkdir(root);
process.env.APPDATA = root;
const app = await startReplay({binary, profile:"player", output:join(root, "app")});
async function call(action) {
  const result = await app.send(action);
  assert(result.ok, JSON.stringify(result));
  return result.result;
}
const click = id => call({op:"click",target:{by:"id",id}});
const state = async () => (await call({op:"inspect",query:"resource-lifecycle"})).resources;
async function expect(fields) {
  for (let i = 0; i < 45; ++i) {
    const observed = await state();
    if (Object.entries(fields).every(([k,v]) => observed[k] === v)) return;
    await call({op:"pause",ms:100});
  }
  assert.fail(JSON.stringify({fields,observed:await state()}));
}
async function settings() {
  await click("window-preferences");
  await click("启动器窗口");
}
async function choose(label, mode) {
  await call({op:"click",target:{by:"label",name:label}});
  await expect({mode});
}
try {
  await call({op:"resize",width:1060,height:740});
  await expect({mode:"balanced", valley:true, inventory:true});
  await click("game-catalog");
  await expect({inventory:true});
  await click("player");
  await expect({inventory:true});
  await settings();
  await call({op:"screenshot"});
  await choose("节约","economy");
  await click("instance-library");
  // The library now draws the interactive player. Economy keeps visible
  // resources and retires the portrait only on leaving that surface.
  await expect({library:true,valley:false,inventory:true});
  await click("download-tasks");
  await expect({library:false,transfers:true,inventory:false});
  await click("player");
  await expect({transfers:false,valley:true,inventory:true});
  await call({op:"pause",ms:500});
  await call({op:"screenshot"});
  await settings();
  await choose("性能","performance");
  await click("player");
  await expect({inventory:true});
  await click("instance-library");
  await expect({library:true});
  await click("download-tasks");
  await expect({library:true,transfers:true,inventory:true});
  await call({op:"preview_memory_pressure"});
  await expect({mode:"performance", library:false,transfers:true,valley:false,inventory:false});
  await click("instance-library");
  await expect({mode:"performance",library:true});
  await settings();
  await choose("均衡","balanced");
  await click("instance-library");
  await expect({library:true});
  await click("player");
  await expect({library:true,valley:true});
  for (let i = 0; i < 6; i++) await call({op:"pause",ms:5000});
  await expect({library:false,valley:true});
  console.log("PASS resource settings, inventory and scene eviction/return, pressure and idle deadline");
} finally {
  await app.close();
}
