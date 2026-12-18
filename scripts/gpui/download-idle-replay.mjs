// A completed receipt beside a genuine throttled transfer. The idle
// assertions use the workbench's read counters, not wall time or CPU.
import assert from "node:assert/strict";
import { createServer } from "node:http";
import { mkdir, readFile, copyFile, readdir } from "node:fs/promises";
import { join, resolve } from "node:path";
import { startReplay } from "./agent-client.mjs";

const [binary, output] = process.argv.slice(2);
assert.ok(binary && output, "Pass a ui-replay executable and a new output directory");
const chunk = Buffer.alloc(32768, 42);
const server = createServer((req, res) => {
  const slow = req.url === "/slow.bin";
  let remaining = slow ? 1024 : 1;
  res.writeHead(200, {
    "Content-Type": "application/octet-stream",
    "Content-Disposition": 'attachment; filename="' + (slow ? "slow" : "fast") + '.bin"',
    "Content-Length": chunk.length * remaining,
    Connection: "close",
  });
  if (req.method === "HEAD") return res.end();
  const timer = setInterval(() => {
    if (--remaining === 0) res.end(chunk);
    else res.write(chunk);
  }, 80);
  res.on("close", () => clearInterval(timer));
});
await new Promise(ok => server.listen(0, "127.0.0.1", ok));
let app;
try {
  app = await startReplay({binary, profile:"player", output});
  const directory = resolve(output, "idle-output");
  await mkdir(directory);
  const call = async action => {
    const r = await app.send(action);
    assert.ok(r.ok, JSON.stringify(r));
    return r.result;
  };
  const id = id => ({by:"id", id});
  const click = name => call({op:"click", target:id(name)});
  const wait = (name, absent = false) => call({op:"wait_for", target:id(name), absent, timeout_ms:5000});
  const pause = ms => call({op:"pause", ms});
  const counts = async () => (await call({op:"inspect", query:"resource-lifecycle"})).resources;
  const submit = async name => {
    await click("from-link");
    for (const [label,text] of [
      ["下载地址", "http://127.0.0.1:" + server.address().port + "/" + name],
      ["保存文件夹", directory],
    ]) {
      await call({op:"click", target:{by:"label", name:label}});
      await call({op:"type", text});
    }
    await click("link-submit");
    await wait("link-submit", true);
  };
  const quiet = async () => {
    await pause(1000);
    const a = await counts();
    assert.ok(a.detail_reads > 0);
    await pause(2200);
    const b = await counts();
    assert.equal(a.task_reads, b.task_reads);
    assert.equal(a.detail_reads, b.detail_reads);
  };
  await call({op:"resize",width:1080,height:740});
  await click("game-catalog");
  await click("center-jobs");
  await submit("fast.bin");
  await wait("back-to-tasks");
  for (let i=0; i<30; i++) {
    if ((await call({op:"inspect",limit:1})).notifications) break;
    await pause(150);
  }
  assert.deepEqual(await readFile(join(directory, "fast.bin")), chunk);
  await submit("slow.bin");
  await wait("暂停");
  await wait("task-current-stage");
  await wait("cache-hit-count");
  await pause(700);
  await call({op:"screenshot"});
  await click("暂停");
  await wait("继续");
  await pause(250);
  await call({op:"screenshot"});
  await quiet();
  await click("继续");
  await wait("暂停");
  await click("back-to-tasks");
  await pause(400);
  const taskRows = (await call({op:"inspect",limit:100})).elements
    .filter(e => e.label?.startsWith("查看任务：链接下载")).sort((a,b)=>a.bounds.y-b.bounds.y);
  assert.equal(taskRows.length,2);
  await click(taskRows[1].id);
  await quiet();
  await click("origins");
  await pause(600);
  const a = await counts();
  await pause(2000);
  const b = await counts();
  assert.ok(b.task_reads > a.task_reads);
  assert.equal(b.detail_reads,a.detail_reads);
  await click("back-to-tasks");
  await wait(taskRows[0].id);
  await click(taskRows[0].id);
  await wait("取消任务");
  await copyFile((await call({op:"screenshot"})).path,join(output,"before-cancel.png"));
  await click("取消任务");
  await wait("取消任务",true);
  await wait("back-to-tasks",true);
  await wait(taskRows[1].id);
  await wait(taskRows[0].id,true);
  assert.deepEqual(await readdir(directory), ["fast.bin"]);
  assert.deepEqual(await readFile(join(directory, "fast.bin")), chunk);
  await pause(450); // the title bar coalesces notifications independently
  await copyFile((await call({op:"screenshot"})).path,join(output,"after-cancel.png"));
  console.log("PASS paused idle, resume, unrelated progress, receipt reuse, origin activity, cancel");
} finally {
  if (app) await app.close();
  server.closeAllConnections();
  await new Promise(ok=>server.close(ok));
}
