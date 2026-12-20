// Exercise a real user-triggered successful download entirely against loopback.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { createServer } from "node:http";
import { mkdir, readFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { startReplay } from "./agent-client.mjs";
import { zip } from "./sample-zip.mjs";
const [binary, output, ...extra] = process.argv.slice(2);
if (!binary || !output || extra.length) {
  console.error("Usage: node scripts/gpui/download-completion-replay.mjs <ui-replay exe> <new output directory>");
  process.exit(2);
}
const bytes = Buffer.from("completion toast replay\n");
// Self-contained public fixture. No external distribution is required.
const pack=zip({"modrinth.index.json": JSON.stringify({
  formatVersion:1,game:"minecraft",versionId:"receipt",name:"山谷来信",
  dependencies:{minecraft:"1.21.1"},files:[]
})});
// Deliver the first response only after the player has left the detail page.
let release;
const background = new Promise(resolve => { release = resolve; });
const handler = createServer(async (request, response) => {
  const archive = request.url.startsWith("/pack?");
  const content = archive ? pack : bytes;
  response.writeHead(200, {
    "Content-Type": "application/octet-stream",
    "Content-Disposition": archive ? 'attachment; filename="selected.mrpack"' : 'attachment; filename="completion-fixture.bin"',
    "Content-Length": content.length,
    Connection: "close",
  });
  if (!archive && request.method !== "HEAD") await background;
  response.end(request.method === "HEAD" ? undefined : content);
});
await new Promise((ok) => handler.listen(0, "127.0.0.1", ok));
let session;
try {
  session = await startReplay({ binary, profile: "player", output });
  const directory = resolve(output, "download-test-output");
  await mkdir(directory);
  const call = async action => {
    const r = await session.send(action);
    assert.equal(r.ok, true, JSON.stringify(r));
    return r.result;
  };
  const id = id => ({by:"id", id});
  const label = name => ({by:"label", name});
  const click = target => call({op:"click",target});
  await call({op:"resize",width:1080,height:740});
  await click(id("game-catalog"));
  await click(id("center-jobs"));
  await click(id("from-link"));
  await click(label("下载地址"));
  await call({op:"type",text:"http://127.0.0.1:" + handler.address().port + "/completion-fixture.bin"});
  await click(label("保存文件夹"));
  await call({op:"type",text:directory});
  await click(id("link-submit"));
  await call({op:"wait_for",target:id("link-submit"),absent:true,timeout_ms:5000});
  await call({op:"wait_for",target:id("task-title"),timeout_ms:4000});
  await click(id("player"));
  await call({op:"wait_for",target:id("play"),timeout_ms:4000});
  release();
  let saved;
  for(let i=0;i<20&&!saved;i++){
    try { saved = await readFile(join(directory, "completion-fixture.bin")); }
    catch(error){if(error.code!=="ENOENT")throw error;await call({op:"pause",ms:150});}
  }
  assert.deepEqual(saved,bytes);
  let count = 0;
  for(let i=0;i<16&&!count;i++){
    count = (await call({op:"inspect",limit:1})).notifications;
    if(!count) await call({op:"pause",ms:150});
  }
  assert.equal(count,1,"one successful download must produce one visible notification");
  await call({op:"pause",ms:350});
  // This toolkit exposes the toast visually; the captured frame is also the evidence
  // for the heading and content, separate from the on-disk success assertion above.
  const evidence = await call({op:"screenshot"});
  await click(id("nav-back"));
  await call({op:"wait_for",target:id("task-reveal"),timeout_ms:4000});
  await call({op:"wait_for",target:id("task-import"),absent:true,timeout_ms:500});
  await call({op:"pause",ms:480});
  assert.equal((await call({op:"inspect",limit:1})).notifications,0,"opening the receipt retires the old success");
  // Temporary download links have no public source page. The next action
  // must use the saved file and still stop at explicit import confirmation.
  await click(id("from-link"));
  await click(label("下载地址"));
  await call({op:"type",text:"http://127.0.0.1:" + handler.address().port + "/pack?temporary=yes"});
  await click(label("保存文件夹"));
  await call({op:"type",text:directory});
  await click(id("link-checksum"));
  await click(label("来源公布的 SHA-1"));
  await call({op:"type",text:createHash("sha1").update(pack).digest("hex")});
  await click(id("link-submit"));
  await call({op:"wait_for",target:id("task-import"),timeout_ms:5000});
  await call({op:"wait_for",target:id("task-source"),absent:true,timeout_ms:500});
  assert.deepEqual(await readFile(join(directory, "selected.mrpack")), pack);
  await call({op:"pause",ms:450});
  assert.equal((await call({op:"inspect",limit:1})).notifications,0,"a visible receipt should not trigger a second success message");
  await call({op:"screenshot"});
  await click(id("task-import"));
  await call({op:"wait_for",target:id("pack-file-name"),timeout_ms:4000});
  const picked=(await call({op:"inspect",query:"pack-file-name"})).elements.find(e=>e.id==="pack-file-name");
  assert.equal(picked.label,"selected.mrpack");
  await call({op:"wait_for",target:id("pack-cost"),timeout_ms:4000});
  await call({op:"wait_for",target:id("pack-install"),timeout_ms:4000});
  await call({op:"pause",ms:450}); // let the dialog finish moving before clicking
  await call({op:"screenshot"});
  await click(id("pack-cancel"));
  await call({op:"wait_for",target:id("pack-install"),absent:true,timeout_ms:4000});
  assert.deepEqual(await readFile(join(directory, "selected.mrpack")), pack);
  await call({op:"wait_for",target:id("task-import"),timeout_ms:4000});
  await call({op:"wait_for",target:label("selected.mrpack"),timeout_ms:4000});
  await call({op:"pause",ms:300});
  await click(id("back-to-tasks"));
  await call({op:"pause",ms:350});
  const tasks=(await call({op:"inspect",limit:120})).elements.filter(e=>e.id?.startsWith("task-job-"));
  assert(tasks.length>=3,"both completions must remain in the list with the prior failure");
  for (const file of ["completion-fixture.bin", "selected.mrpack"]) {
    assert.equal(tasks.filter(row=>row.label.includes(file)).length,1,"completed file must be identifiable in history");
  }
  assert(tasks.every(row=>!row.label.includes("temporary=yes")));
  await call({op:"screenshot"});
  console.log(JSON.stringify({downloaded: saved.length, screenshot:evidence, taskRows:tasks.length}));
} finally {
  release();
  if(session) await session.close();
  await new Promise(ok=>handler.close(ok));
}
