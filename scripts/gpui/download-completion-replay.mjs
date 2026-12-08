// Exercise a real user-triggered successful download entirely against loopback.
import assert from "node:assert/strict";
import { createServer } from "node:http";
import { mkdir, readFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { startReplay } from "./agent-client.mjs";
const [binary, output, ...extra] = process.argv.slice(2);
if (!binary || !output || extra.length) {
  console.error("Usage: node scripts/gpui/download-completion-replay.mjs <ui-replay exe> <new output directory>");
  process.exit(2);
}
const bytes = Buffer.from("completion toast replay\n");
const handler = createServer((request, response) => {
  response.writeHead(200, {
    "Content-Type": "application/octet-stream",
    "Content-Disposition": 'attachment; filename="completion-fixture.bin"',
    "Content-Length": bytes.length,
    Connection: "close",
  });
  response.end(request.method === "HEAD" ? undefined : bytes);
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
  console.log(JSON.stringify({downloaded: saved.length, screenshot:evidence}));
} finally {
  if(session) await session.close();
  await new Promise(ok=>handler.close(ok));
}
