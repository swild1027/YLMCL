import assert from "node:assert/strict";
import fs from "node:fs/promises";
import path from "node:path";

export async function checkConfigBackup({ inFrame, poll, capture, root }) {
  const click = (label) =>
    inFrame(`[...document.querySelectorAll("button")]
    .find(b => b.textContent === ${JSON.stringify(label)} && !b.disabled)?.click();void 0`);
  const get = (file) => fs.readFile(path.join(root, file), "utf8");
  const put = async (file, data) => {
    const full = path.join(root, file);
    await fs.mkdir(path.dirname(full), { recursive: true });
    await fs.writeFile(full, data);
  };
  const source = () =>
    inFrame('document.querySelector(".config-panel textarea")?.value');
  const wantSource = (text) =>
    poll(async () => (await source())?.includes(text), "config source " + text);
  const setSource = (text) =>
    inFrame(`(() => {
    const area = document.querySelector(".config-panel textarea");
    area.value = ${JSON.stringify(text)};area.dispatchEvent(new Event("input"));
  })()`);
  const readConfig = async (file, expected) => {
    await inFrame(
      `document.querySelector('#content .field input').value = ${JSON.stringify(file)};void 0`,
    );
    await click("读取配置");
    await wantSource(expected);
  };
  const properties = "# original\r\nallow-flight=false\ndifficulty=normal\r\n"
    + "bare-key\r\nlabel=previous\nlabel=two\\\r\n  lines\r\n"
    + "escaped\\ key : previous\nconstructor=known\r\n";
  await put("server.properties", properties);
  await put(
    "plugins/Fixture/config.yml",
    "# keep this comment\nlimits:\n  enabled: false # keep inline\n  capacity: 20\n",
  );
  await put("plugins/Fixture/playerdata.yml", "experience: 2\n");
  await put("world/level.dat", "world metadata");
  await put("world/region/r.0.0.mca", "old terrain");
  await put("world/playerdata/alex.dat", "old inventory");
  await put("mods/example.jar", "old mod");
  await click("配置与扩展");
  await readConfig("server.properties", "allow-flight=false");
  const flight =
    'document.querySelector(".config-fields input[type=checkbox]")';
  await inFrame(`${flight}.click();void 0`);
  assert.equal(
    await source(),
    properties.replace("allow-flight=false", "allow-flight=true").replace(/\r\n/g, "\n"),
  );
  assert.equal(
    await inFrame('document.querySelector(".config-fields select").value'),
    "normal",
  );
  assert.equal(await inFrame(`(() => {
    const fields = [...document.querySelectorAll(".config-field")];
    const input = name => fields.find(row => row.firstChild.textContent === name)?.querySelector("input");
    if (input("label") || input("constructor")?.value !== "known") return false;
    const bare = input("bare-key");
    const escaped = input("escaped key");
    if (bare?.value !== "" || escaped?.value !== "previous") return false;
    bare.value = "enabled";
    bare.dispatchEvent(new Event("change"));
    escaped.value = "changed";
    escaped.dispatchEvent(new Event("change"));
    return true;
  })()`), true);
  await setSource((await source()) + "max-players=35\n");
  await poll(
    () =>
      inFrame(
        '[...document.querySelectorAll(".config-field")].some(row => row.textContent.includes("max-players"))',
      ),
    "new properties field",
  );
  await capture("configuration-properties");
  await click("保存到维护草稿");
  await poll(
    () =>
      inFrame(
        'document.querySelector("#notice").textContent.includes("已加入维护草稿")',
      ),
    "configuration draft saved",
  );
  assert.equal(
    await get("server.properties"),
    properties,
  );
  assert.equal(await inFrame('(async () => (await rpc("pending")).changes.find(p => p.target === "server.properties").after)()'),
    properties.replace("allow-flight=false", "allow-flight=true")
      .replace("bare-key\r\n", "bare-key=enabled\r\n")
      .replace("escaped\\ key : previous", "escaped\\ key : changed")
      + "max-players=35\r\n");

  await readConfig("plugins/Fixture/config.yml", "enabled: false");
  await inFrame(`${flight}.click();void 0`);
  assert.equal(
    await source(),
    "# keep this comment\nlimits:\n  enabled: true # keep inline\n  capacity: 20\n",
  );
  await setSource((await source()) + "  label: sample\n");
  await poll(
    () =>
      inFrame(
        '[...document.querySelectorAll(".config-field")].some(row => row.textContent.includes("label"))',
      ),
    "new YAML field",
  );
  await capture("configuration-yaml");
  await setSource("limits: [\n");
  await poll(
    () =>
      inFrame(
        'document.querySelector(".config-feedback").textContent.includes("语法")',
      ),
    "invalid YAML feedback",
  );
  assert.equal(
    await inFrame(
      '[...document.querySelectorAll("button")].find(b=>b.textContent==="保存到维护草稿").disabled',
    ),
    true,
  );

  await click("备份");
  await poll(()=>inFrame('document.querySelector("h1").textContent==="世界回退点"'),"world checkpoints area");
  await poll(()=>inFrame('[...document.querySelectorAll("button")].some(b=>b.textContent==="创建世界回退点" && !b.disabled)'),"checkpoint controls loaded");
  await click("创建世界回退点");
  await poll(()=>inFrame('!!document.querySelector(".point-choices button")'),"native world checkpoint created");
  await capture("local-worldpoint");
  await put("world/newer.dat","post-checkpoint");
  await click("回到这个时间点…");
  await poll(()=>inFrame('!!document.querySelector("dialog[open]")'),"live world rollback confirmation");
  await click("确认回退世界");
  await poll(()=>inFrame('document.querySelector("#notice").textContent.includes("已回退世界")'),"world rollback published");
  assert.equal(await get("world/playerdata/alex.dat"),"old inventory");
  await assert.rejects(get("world/newer.dat"),{code:"ENOENT"});
  await poll(()=>inFrame('document.querySelector(".point-choices")?.textContent.includes("回退前 · 自动留底")'),"safety point appears");
  assert.equal(await get("server.properties"),properties);
  await click("整服备份");
  await poll(
    () =>
      inFrame(
        'document.querySelector("#content").textContent.includes("备份时间轴")',
      ),
    "timeline ready",
  );
  await click("创建备份");
  await poll(
    () =>
      inFrame('document.querySelectorAll(".backup-timeline li").length===1'),
    "initial history",
  );
  await put("world/region/r.0.0.mca", "new terrain");
  await put("world/region/r.1.0.mca", "new chunk");
  await put("world/playerdata/alex.dat", "new inventory");
  await put("server.properties", "motd=new");
  await put("mods/example.jar", "new mod");
  await put("plugins/Fixture/playerdata.yml", "experience: 5\n");
  await poll(() => inFrame('!![...document.querySelectorAll(".member-choice span")].find(n=>n.textContent==="server.properties")'), "snapshot file inventory");
  await inFrame('[...document.querySelectorAll(".member-choice span")].find(n=>n.textContent==="server.properties").click();void 0');
  await click("预览文本");
  await poll(() => inFrame('document.querySelector(".selected-member pre")?.textContent.includes("allow-flight=false")'), "exact saved config preview");
  const copyDir=path.join(path.dirname(root),"single-file");
  await fs.mkdir(copyDir);
  // Substitute only the OS folder picker. The same button and native verified copy are exercised.
  await inFrame("window.workspacePicker=rpc;rpc=(op,...args)=>op==='pick'?Promise.resolve("+JSON.stringify(copyDir)+"):workspacePicker(op,...args);void 0");
  try {await click("另存一份…");await poll(async()=> (await fs.readFile(path.join(copyDir,"server.properties"),"utf8"))===properties,"single-file export");}
  finally {await inFrame("rpc=window.workspacePicker;delete window.workspacePicker;void 0");}
  assert.equal(await get("server.properties"), "motd=new");
  await capture("snapshot-file");
  await click("恢复到「测试工作台」…");
  await poll(
    () => inFrame('!!document.querySelector(".rollback-dialog[open]")'),
    "restore confirmation",
  );
  assert.equal(
    await inFrame(
      'document.querySelector(".rollback-dialog .primary").disabled',
    ),
    true,
  );
  await inFrame(
    'document.querySelector(".rollback-options input").click();void 0',
  );
  await poll(
    () =>
      inFrame(
        'document.querySelector(".rollback-paths").textContent.includes("region")',
      ),
    "map-only preview",
  );
  assert.equal(
    await inFrame(
      'document.querySelector(".rollback-paths").textContent.includes("playerdata")',
    ),
    false,
  );
  await capture("rollback-confirmation");
  await click("确认恢复");
  await poll(
    () =>
      inFrame('document.querySelectorAll(".backup-timeline li").length===2'),
    "pre-restore safety backup",
  );
  assert.equal(await get("world/region/r.0.0.mca"), "old terrain");
  await assert.rejects(get("world/region/r.1.0.mca"), { code: "ENOENT" });
  assert.equal(await get("world/playerdata/alex.dat"), "new inventory");
  assert.equal(await get("mods/example.jar"), "new mod");
  await inFrame(
    'document.querySelector(".backup-timeline li:last-child button").click();void 0',
  );
  await click("恢复到「测试工作台」…");
  await poll(
    () => inFrame('!!document.querySelector(".rollback-dialog[open]")'),
    "configuration confirmation",
  );
  await inFrame(
    'document.querySelectorAll(".rollback-options input")[1].click();void 0',
  );
  await poll(
    () =>
      inFrame(
        'document.querySelector(".rollback-paths").textContent.includes("example.jar")',
      ),
    "mod restore preview",
  );
  await click("确认恢复");
  await poll(
    () =>
      inFrame('document.querySelectorAll(".backup-timeline li").length===3'),
    "after configuration rollback",
  );
  assert.equal(await get("mods/example.jar"), "old mod");
  assert.equal(await get("world/playerdata/alex.dat"), "new inventory");
  assert.equal(await get("plugins/Fixture/playerdata.yml"), "experience: 5\n");
  await capture("backup-timeline");
  const sample = await inFrame(`(async () => {
    const savedRpc = rpc;
    const entries = Array.from({length:10000}, (_,i)=>({id:"test-"+i,createdAt:10000-i,count:i}));
    const original = document.querySelector("#content > div");
    const view = el("div");
    original.replaceWith(view);
    releaseList?.();
    try {
      rpc = (op,...args) => op === "backups" ? Promise.resolve(entries) : savedRpc(op,...args);
      await renderBackupTimeline(view,{state:"stopped"});
      const list = view.querySelector(".backup-timeline");
      list.scrollTop = list.scrollHeight;
      await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
      return {count:list.querySelectorAll("li").length,last:list.querySelector("li:last-of-type button").dataset.id};
    } finally { rpc = savedRpc; }
  })()`);
  assert.ok(sample.count > 0 && sample.count < 100);
  assert.equal(sample.last, "test-9999");
  console.log("10,000 backup records mounted", sample.count, "rows; last backup reachable");
  console.log(
    "PASS config source round-trip and scoped world/config rollback with player state and safety backups",
  );
}
