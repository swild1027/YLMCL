import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { createHash } from 'node:crypto';
import { mkdir, readFile, writeFile, stat } from 'node:fs/promises';
import { resolve, join } from 'node:path';
import { spawn } from 'node:child_process';

// Run a native debug binary while `pnpm dev:native` serves the current UI.
// Every instance/profile/record belongs to the new, explicitly supplied scratch directory.
const [binary, scratchArg, portArg = '9417', scenario = 'controls'] = process.argv.slice(2);
if (!binary || !scratchArg) throw new Error('usage: node native-task-smoke.mjs <binary> <new-absolute-scratch-dir> [CDP-port] [controls|links|latency]');
if (!['controls', 'links', 'latency'].includes(scenario)) throw new Error('unknown smoke scenario');
const scratch = resolve(scratchArg), port = Number(portArg);
await mkdir(scratch, { recursive: false });
const dataDir = join(scratch, 'data');
const profile = join(scratch, 'webview');
const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));
async function poll(read, label, timeout = 15000) {
  const began = Date.now();
  while (Date.now() - began < timeout) {
    try { const value = await read(); if (value) return value; } catch {}
    await sleep(100);
  }
  throw new Error(label);
}
const payload = Buffer.alloc(2 * 1024 * 1024, 6);
const hash = createHash('sha1').update(payload).digest('hex');
const server = createServer(async (request, response) => {
  if (request.url === '/html') {
    response.writeHead(200, { 'Content-Type': 'text/html' });
    response.end('<html>Sign in</html>');
    return;
  }
  if (request.url === '/link.bin') {
    response.writeHead(200, { 'Content-Disposition': 'attachment; filename="native-link.bin"' });
    response.write(payload.subarray(0, 4096));
    await sleep(300);
    response.end(payload.subarray(4096));
    return;
  }
  response.writeHead(200, { 'Content-Length': payload.length });
  for (let offset = 0; offset < payload.length && !response.destroyed; offset += 4096) {
    response.write(payload.subarray(offset, offset + 4096));
    await sleep(25);
  }
  response.end();
});
await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
const fixture = join(scratch, 'controlled-pack.json');
await writeFile(fixture, JSON.stringify({
  status: 'success', parent: 125, name: '受控恢复验证',
  targets: [{ name: 'minecraft', version: '1.20.1', type: 'game' }],
  files: [{ path: './config/', name: 'control.bin', type: 'mod',
    url: `http://127.0.0.1:${server.address().port}/file`, size: payload.length, sha1: hash }]
}));
let child, ws, nextId = 0;
const pending = new Map();
let log = '';
async function launch() {
  child = spawn(resolve(binary), [`--data-dir=${dataDir}`, `--webview-data-dir=${profile}`], {
    windowsHide: true,
    env: { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port} --remote-allow-origins=*` },
    stdio: ['ignore', 'pipe', 'pipe'],
  });
  child.stdout.on('data', b => { log += b; }); child.stderr.on('data', b => { log += b; });
  child.on('error', e => { log += String(e); });
  const page = await poll(async () => {
    const pages = await fetch(`http://127.0.0.1:${port}/json/list`).then(r => r.json());
    return pages.find(p => p.type === 'page' && /127\.0\.0\.1:1420|tauri\.localhost/.test(p.url));
  }, 'native webview did not start', 30000);
  ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((resolve, reject) => { ws.addEventListener('open', resolve, { once: true }); ws.addEventListener('error', reject, { once: true }); });
  ws.onmessage = ({ data }) => { const message = JSON.parse(data); pending.get(message.id)?.(message); };
  await poll(() => run('Boolean(window.__TAURI_INTERNALS__ && document.querySelector(".native-home"))'), 'native home unavailable', 25000);
}
async function cdp(method, params = {}) {
  const id = ++nextId;
  const message = await new Promise(resolve => { pending.set(id, resolve); ws.send(JSON.stringify({ id, method, params })); });
  pending.delete(id);
  if (message.error || message.result?.exceptionDetails) throw new Error(JSON.stringify(message.error ?? message.result.exceptionDetails));
  return message.result;
}
async function run(expression) { return (await cdp('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true })).result.value; }
const invoke = (command, args = {}) => run(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(command)},${JSON.stringify(args)})`);
const tasks = () => invoke('list_downloads').then(list => list.tasks);
async function click(text) {
  await poll(() => run(`Boolean([...document.querySelectorAll('button')].find(b=>b.textContent.trim()===${JSON.stringify(text)}&&!b.disabled))`), `button unavailable: ${text}`);
  await run(`[...document.querySelectorAll('button')].find(b=>b.textContent.trim()===${JSON.stringify(text)}&&!b.disabled).click()`);
}
async function capture(name) { const shot = await cdp('Page.captureScreenshot', { format: 'png' }); await writeFile(join(scratch, name), Buffer.from(shot.data, 'base64')); }
async function close() {
  await run(`void window.__TAURI_INTERNALS__.invoke('plugin:window|close', {label:'main'})`);
  ws.close();
  await poll(() => child.exitCode !== null, 'native close did not await/stop writers', 10000);
}
const partial = join(dataDir, 'cache', `${hash}.blob.part`);
async function linkScenario() {
  const output = join(scratch, 'downloads');
  await mkdir(output);
  await run("location.hash = '#download?category=tasks'");
  const origin = 'http://127.0.0.1:' + server.address().port;
  async function submit(path, duplicate = false) {
    await click('从链接下载');
    const fill = (selector, value) => run(
      "(() => { const input=document.querySelector(" + JSON.stringify(selector) +
      "); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(input," +
      JSON.stringify(value) + "); input.dispatchEvent(new Event('input',{bubbles:true})); })()"
    );
    await fill('dialog[open] input[type=url]', origin + path);
    await fill('dialog[open] .path-field input', output);
    if (duplicate) await run("(() => { const form=document.querySelector('dialog[open] form'); form.requestSubmit(); form.requestSubmit(); })()");
    else await click('开始下载');
    await poll(() => run("!document.querySelector('dialog[open]')"), 'task did not release link dialog');
  }
  await submit('/link.bin', true);
  const saved = await poll(async () => (await tasks()).find(task => task.state === 'succeeded'), 'link task did not complete');
  assert.equal(saved.kind, 'url');
  assert.equal(saved.result.verification, 'local_fingerprint');
  assert.equal(saved.result.sha1, hash);
  assert.deepEqual(await readFile(join(output, 'native-link.bin')), payload);
  assert.equal((await tasks()).length, 1, 'double submit created more than one task');
  await poll(() => run("document.body.textContent.includes('只有本地指纹')"), 'verification label missing');
  await sleep(250);
  await capture('link-saved.png');
  await submit('/html');
  const failed = await poll(async () => (await tasks()).find(task => task.state === 'failed'), 'HTML response was not rejected');
  assert.equal(failed.error.code, 'link_requires_action');
  assert.equal(failed.source_page, origin + '/html');
  await poll(() => run("[...document.querySelectorAll('button')].some(b=>b.textContent.trim()==='打开来源')"), 'source action missing');
  await sleep(250);
  await capture('link-recovery.png');
  await click('导入本地整合包');
  await poll(() => run("Boolean(document.querySelector('dialog[open] .path-field input'))"), 'local import action did not open picker form');
  await run("document.querySelector('dialog[open] button[aria-label=关闭对话框]').click()");
  await poll(() => run("!document.querySelector('dialog[open]')"), 'local import form did not close');
  await cdp('Page.reload');
  await poll(() => run("document.querySelectorAll('.native-job').length === 2"), 'reload duplicated or lost link tasks');
  assert.equal((await tasks()).find(task => task.state === 'succeeded').task_id, saved.task_id);
  await close();
  await writeFile(join(scratch, 'result.json'), JSON.stringify({passed:true, realNativeWindow:true, realNetworkAndWrites:true, checks:['paste and save unknown-length link','double submission creates one task','verification label','HTML rejection and recovery actions','reload keeps task identity']}, null, 2));
  console.log('PASS native link save, verification and source actions; evidence:', scratch);
}

async function controlScenario() {
  await click('导入整合包');
  await poll(() => run('Boolean(document.querySelector("dialog[open] .path-field input"))'), 'import dialog unavailable');
  await run(`(() => { const input=document.querySelector('dialog .path-field input'); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(input,${JSON.stringify(fixture)}); input.dispatchEvent(new Event('input',{bubbles:true})); })()`);
  await click('导入并安装');
  await poll(() => run('!document.querySelector("dialog[open]") && Boolean(document.querySelector(".native-download-float"))'), 'accepted task did not release dialog');
  const first = await poll(async () => (await tasks())[0], 'task not registered');
  await poll(async () => (await stat(partial)).size > 0, 'no real cache writer');
  const firstInstanceId=(await tasks()).find(task=>task.task_id===first.task_id).instance_id;
  assert(firstInstanceId);
  await run('document.querySelector(".native-download-float").click()');
  await click('暂停');
  await poll(async () => (await tasks())[0].state === 'paused', 'pause fact missing');
  await sleep(150); const before = (await stat(partial)).size;
  await sleep(700); assert.equal((await stat(partial)).size, before, 'paused writer kept writing');
  await capture('paused.png');
  await cdp('Page.reload');
  await poll(() => run('document.querySelectorAll(".native-job").length===1'), 'reload duplicated/lost task');
  assert.equal((await tasks())[0].task_id, first.task_id);
  await click('继续');
  await poll(async () => (await stat(partial)).size > before, 'resume did not restore real writing');
  await click('取消任务');
  await poll(async () => (await tasks())[0].state === 'cancelled', 'cancel did not settle');
  assert(!(await invoke('list_instances')).instances.some(instance=>instance.id===firstInstanceId));
  assert.equal((await tasks())[0].can_retry, false);
  const second = await invoke('start_download', { recipe: { kind: 'import_pack', request: { pack: {path:fixture}, installer_java:null } } });
  await poll(async () => (await stat(partial)).size > 0 && (await tasks()).find(task=>task.task_id===second.task_id)?.instance_id, 'second writer missing');
  const secondInstanceId=(await tasks()).find(task=>task.task_id===second.task_id).instance_id;
  await click('暂停');
  await poll(async () => (await tasks()).find(t=>t.task_id===second.task_id)?.state === 'paused', 'second pause missing');
  await close();
  await launch();
  const restored = await poll(async () => (await tasks()).find(t=>t.task_id===second.task_id), 'history missing after native restart');
  assert.equal(restored.state, 'requires_resume');
  assert.equal(restored.can_retry, true);
  assert.equal((await tasks()).find(t=>t.task_id===first.task_id).state, 'cancelled');
  assert((await invoke('list_instances')).instances.some(instance=>instance.id===secondInstanceId), 'shutdown removed recoverable instance');
  await run('location.hash="#download?category=tasks"');
  await poll(() => run('document.querySelectorAll(".native-job").length===2'), 'history not rendered');
  await capture('recovered.png');
  await click('继续任务');
  const retried = await poll(async () => (await tasks()).find(t=>t.task_id===second.task_id && t.execution_id!==restored.execution_id), 'continue did not create new execution');
  assert.equal(retried.attempt, 2);
  assert.equal(retried.previous_attempts.length, 1);
  await poll(async () => (await tasks()).find(t=>t.task_id===second.task_id)?.network_bytes > 0, 'continued task did not resume transport');
  await click('取消任务');
  await poll(async () => (await tasks()).find(t=>t.task_id===second.task_id)?.state==='cancelled', 'continued cancellation did not settle');
  assert(!(await invoke('list_instances')).instances.some(instance=>instance.id===secondInstanceId), 'continued import leaked its instance');
  assert.equal((await tasks()).find(task=>task.task_id===second.task_id).instance_id, secondInstanceId, 'continue must reuse the owned instance');
  await capture('settled.png');
  await close();
  await writeFile(join(scratch, 'result.json'), JSON.stringify({ passed:true, realNativeWindow:true, realNetworkAndWrites:true, checks:['immediate UI acceptance','pause stops writes','reload retains stable task','resume restores writes','cancel waits and removes only owned instance','native close waits paused writer','restart requires explicit continue','continue keeps task id with new execution','no duplicate instance'] }, null, 2));
  console.log('PASS native task control, reload, close/restart and explicit continue; evidence:', scratch);
}

async function latencyScenario() {
  const task = await invoke('start_download', { recipe: { kind: 'import_pack', request: { pack: { path: fixture }, installer_java: null } } });
  await poll(async () => (await stat(partial)).size > 0, 'latency sample needs an active writer');
  await run('location.hash="#download?category=tasks"');
  await poll(() => run('document.querySelectorAll(".native-job").length===1'), 'latency task not rendered');
  const samples = [];
  for (let i = 0; i < 20; i++) {
    const [action, expected, nextAction] = i % 2 === 0 ? ['暂停', 'paused', '继续'] : ['继续', 'running', '暂停'];
    await poll(() => run(`[...document.querySelectorAll('button')].some(b=>b.textContent.trim()===${JSON.stringify(action)}&&!b.disabled)`), 'latency control unavailable');
    const elapsedMs = await run(`(async () => {
      const button = [...document.querySelectorAll('button')].find(b=>b.textContent.trim()===${JSON.stringify(action)}&&!b.disabled);
      if (!button) throw new Error('latency control changed before click');
      const began = performance.now();
      button.click();
      while (performance.now() - began < 3000) {
        const { tasks } = await window.__TAURI_INTERNALS__.invoke('list_downloads');
        const accepted = tasks.some(t=>t.task_id===${JSON.stringify(task.task_id)}&&t.state===${JSON.stringify(expected)});
        const displayed = [...document.querySelectorAll('button')].some(b=>b.textContent.trim()===${JSON.stringify(nextAction)}&&!b.disabled);
        if (accepted && displayed) return performance.now() - began;
        await new Promise(resolve=>setTimeout(resolve, 10));
      }
      throw new Error('latency state or render did not settle');
    })()`);
    samples.push({ action, elapsedMs });
  }
  await click('取消任务');
  await poll(async () => (await tasks()).some(t => t.task_id === task.task_id && t.state === 'cancelled'), 'latency sample left an active task');
  await close();
  const values = samples.map(s => s.elapsedMs).sort((a, b) => a - b);
  const result = { metric: 'button click to native accepted state and updated action; writer quiescence measured separately by controls', p50Ms: values[9], p95Ms: values[18], samples };
  await writeFile(join(scratch, 'result.json'), JSON.stringify(result, null, 2));
  console.log('Native button P50/P95:', result.p50Ms, result.p95Ms);
  assert(result.p95Ms <= 200, 'latency exceeds D7 target');
}

try {
  await launch();
  await ({ controls: controlScenario, links: linkScenario, latency: latencyScenario }[scenario])();
} finally {
  ws?.close();
  if (child && child.exitCode === null) child.kill();
  server.closeAllConnections(); server.close();
  await writeFile(join(scratch, 'native.log'), log);
}
