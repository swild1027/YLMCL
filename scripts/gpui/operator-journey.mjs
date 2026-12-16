// Only the signed local QA fixture. No real game, external panel or user profile.
import assert from "node:assert/strict";
import { mkdir, copyFile, writeFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { startReplay } from "./agent-client.mjs";

const [binary, destination, ...extra] = process.argv.slice(2);
assert(binary && destination && !extra.length, "Supply ui-replay binary and new evidence directory");
for (const name of ["YLMCL_OPERATOR_QA_ROOT","YLMCL_OPERATOR_QA_SUITE","YLMCL_COMPAT_JDK"]) {
  assert(process.env[name], "Missing "+name);
}
const output = resolve(destination);
await mkdir(output);
process.env.APPDATA = join(output,"appdata");
await mkdir(process.env.APPDATA);
delete process.env.YLMCL_CURSEFORGE_API_KEY;
process.env.YLMCL_REPLAY_OPERATOR = "local";
// Keep eligibility, placement and status independent of the decorative animation.
process.env.YLMCL_REPLAY_STATIC_ART = "1";

const app = await startReplay({ binary, profile:"operator", output:join(output,"trace") });
const evidence = [];
try {
  async function send(op,args = {}) {
    const response = await app.send({op,...args});
    assert.equal(response.ok,true,JSON.stringify(response));
    return response.result;
  }
  const target = id => ({by:"id",id});
  const click = id => send("click",{target:target(id)});
  const wait = id => send("wait_for",{target:target(id), timeout_ms:5000});
  const idle = ms => send("pause",{ms});
  const controls = async () => (await send("inspect",{limit:160})).elements;
  async function state() {
    const snapshot = await send("inspect",{query:"operator-stage"});
    assert(!snapshot.active && !snapshot.pressed);
    assert(snapshot.operator, "No signed operator workspace");
    return snapshot.operator;
  }
  async function settled(expected) {
    for(let i=0; i<70; ++i) {
      const data=await state();
      if(data.state===expected && !data.writing && data.details && !data.reading) return data;
      await idle(170);
    }
    assert.fail("Did not reach "+expected);
  }
  async function capture(name) {
    await idle(270);
    const {path,width,height}=await send("screenshot");
    await copyFile(path,join(output,name+".png"));
    const info=await state();
    assert(!info.core.scheduled && info.core.draws==null, "Expected the static art path");
    evidence.push({name,width,height,state:info.state,tab:info.tab,trial:info.trial});
  }
  async function joinButtons(expected) {
    const buttons = (await controls()).filter(e=>e.id?.startsWith("join-client-"));
    assert.equal(buttons.length,2,JSON.stringify(buttons));
    const v20=buttons.find(e=>e.label.endsWith("1.20.1"));
    const v21=buttons.find(e=>e.label.endsWith("1.21.1"));
    assert(v20 && v21 && v20.id!==v21.id);
    assert.equal(Boolean(v20.disabled),!expected);
    assert.equal(v21.disabled,true,"wrong version must stay blocked");
  }

  await send("resize",{width:1220,height:820});
  const start=await settled("stopped");
  assert.equal(start.count,1);
  assert.equal(start.core.running,false);
  assert(start.installed && start.selected && !start.trial);
  const buttons=await controls();
  assert(buttons.some(e=>e.id==="overview" && e.label?.includes("云杉港 · 联跑样本")));
  await joinButtons(false);
  await capture("01-offline");
  await click("manage-client-links");
  await wait("refresh-client-links");
  await capture("02-linked");
  await click("operator-display");
  await wait("restore-default-overview");
  await capture("03-display");
  await click("overview");
  await wait("power");
  await click("power");
  const running=await settled("running");
  assert.equal(running.selected,start.selected);
  assert.equal(running.core.running,true);
  assert(running.generation,"live generation required");
  await joinButtons(true);
  await capture("04-ready");
  await click("terminal");
  await wait("terminal-command-shortcut-0");
  await capture("05-terminal");
  await click("警告与报错");
  await wait("reset-log-filter");
  await capture("06-filter");
  await click("reset-log-filter");
  await wait("terminal-command-shortcut-0");
  const restored=await controls();
  assert(restored.some(e=>e.label?.includes("Done (0.01s)")));
  assert(restored.find(e=>e.id==="send-command")?.disabled);
  await click("terminal-command-shortcut-0");
  assert.equal(Boolean((await controls()).find(e=>e.id==="send-command")?.disabled),false);
  await capture("07-filled");
  await click("players");
  await wait("permission-unavailable");
  const vanilla=await controls();
  assert(vanilla.some(e=>e.id==="permission-unavailable"&&e.label.includes("原版")));
  assert(!vanilla.some(e=>e.id==="permission-bridge-stage"||e.id==="query-permission"));
  assert(vanilla.some(e=>e.id==="online-players"&&!e.disabled));
  await send("resize",{width:900,height:620});
  await capture("08-permissions");
  await click("operations");
  await wait("power");
  await joinButtons(true);
  await capture("09-compact");
  await click("power");
  const end=await settled("stopped");
  assert.equal(end.selected,start.selected);
  assert.equal(end.core.running,false);
  await joinButtons(false);
  await capture("10-stopped");
  await writeFile(join(output,"verified.json"),JSON.stringify(evidence,null,2));
  console.log("Signed local rehearsal passed, "+evidence.length+" captures");
} finally {
  await app.close();
}
