// Direct-only synthetic origin. No forwarding, no remote fixtures or player data.
// Example: node scripts/download-engine/direct-site.mjs <test.exe> mods transfer 80 1000 24 40
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { performance } from 'node:perf_hooks';

const [binary, input, mode, latency, rate, perStream = rate, parallel = '128', rawWidth = '128'] = process.argv.slice(2);
const [delay, mbps, streamMbps, slots] = [latency, rate, perStream, parallel].map(Number);
assert(Number.isSafeInteger(+rawWidth) && +rawWidth >= 1 && +rawWidth <= 256);
assert(binary && input && ['raw', 'transfer', 'managed'].includes(mode));
assert(Number.isSafeInteger(delay) && delay >= 0 && delay <= 1000);
assert([mbps, streamMbps].every(n => Number.isFinite(n) && n >= 1 && n <= 10000));
assert(Number.isSafeInteger(slots) && slots >= 1 && slots <= 256);

const sha = value => createHash('sha1').update(value).digest('hex');
function sizesFor(shape) {
  if (shape === 'mods') return Array(96).fill(2 * 1024 ** 2);
  if (shape === 'tiny') return Array(1024).fill(12 * 1024);
  // Only the sizes of unique objects are used. Do not serve the index or game data.
  const index = readFileSync(shape);
  assert(['0c8f43b28f837869c1e54a6aeb22c396a1548946', '8a45c6be38ac9486b04944bffcb96f8aae1b0649'].includes(sha(index)));
  const unique = new Map(Object.values(JSON.parse(index).objects).map(o => [o.hash, o.size]));
  return Array.from(unique.values());
}
const objects = {};
const files = new Map();
for (const [i, size] of sizesFor(input).entries()) {
  const body = Buffer.alloc(size, (i + 17) % 255);
  if (size >= 4) body.writeUInt32LE(i);
  const hash = sha(body);
  const route = '/' + hash.slice(0, 2) + '/' + hash;
  assert(!files.has(route));
  files.set(route, body);
  objects['sounds/test/' + String(i).padStart(5, '0') + '.ogg'] = {hash, size};
}
files.set('/index', Buffer.from(JSON.stringify({ objects })));
files.set('/client', Buffer.from('client'));

// One token bucket across all sockets and one per response. Yield to sockets
// between rounds instead of depending on the Windows sleep timer resolution.
const waiting = new Set();
let last = 0, credit = 0, timer;
function pump() {
  const now = performance.now();
  credit = Math.min(credit + (now - last) * mbps * 125, mbps * 1250);
  last = now;
  for (const part of waiting) {
    if (part.res.destroyed) { waiting.delete(part); continue; }
    const left = part.body.length - part.offset;
    const cost = Math.min(16384, Math.floor(mbps * 1250), left);
    if (credit < cost) break;
    part.credit = Math.min(65536, part.credit + (now - part.at) * streamMbps * 125);
    part.at = now;
    if (part.credit < cost) continue;
    const n = Math.min(32768, Math.floor(credit), Math.floor(part.credit), left);
    waiting.delete(part);
    const chunk = part.body.subarray(part.offset, part.offset + n);
    part.offset += n;
    part.credit -= n;
    credit -= n;
    if (n === left) part.res.end(chunk);
    else if (part.res.write(chunk)) waiting.add(part);
    else part.res.once('drain', () => enqueue(part));
  }
  timer = waiting.size ? setImmediate(pump) : undefined;
}
function enqueue(part) {
  waiting.add(part);
  if (!timer) {
    last = Math.max(performance.now() - 1, last);
    timer = setImmediate(pump);
  }
}

let first, lastByte, received = 0, total = 0, outstanding = 0, peak = 0, active = 0;
const backlog = [];
const server = createServer((req, res) => {
  const body = files.get(req.url);
  if (req.method !== 'GET' || !body) { res.writeHead(404).end(); return; }
  first ??= performance.now();
  peak = Math.max(peak, ++outstanding);
  received++;
  res.setHeader('Content-Length', body.length);
  res.once('finish', () => {
    lastByte = performance.now();
    total += body.length;
    outstanding--;
    active--;
    backlog.shift()?.();
  });
  function reply() {
    if (active >= slots) { backlog.push(reply); return; }
    active++;
    enqueue({body, res, offset: 0, credit: 0, at: performance.now()});
  }
  if (delay) setTimeout(reply, delay);
  else reply();
});
const work = mkdtempSync(join(tmpdir(), 'ylmcl-direct-'));
try {
  const index = join(work, 'index.json');
  writeFileSync(join(work, '.ylmcl-test-root'), '');
  writeFileSync(index, files.get('/index'));
  await new Promise((ok, fail) => server.once('error', fail).listen(0, '127.0.0.1', ok));
  const env = {...process.env};
  for (const key of Object.keys(env)) if (/^(http|https|all|no)_proxy$/i.test(key)) delete env[key];
  Object.assign(env, {NO_PROXY: '*', TMP: work, TEMP: work, TMPDIR: work,
    YLMCL_DIRECT_PORT: String(server.address().port), YLMCL_DIRECT_MODE: mode,
    YLMCL_DIRECT_INDEX: index, YLMCL_RAW_WIDTH: rawWidth, YLMCL_INSTALL_TIMING: '1'});
  const child = spawn(resolve(binary), ['--ignored', '--exact', 'direct_site::measure', '--nocapture'],
    {env, windowsHide: true, stdio: ['ignore', 'inherit', 'inherit']});
  const status = await new Promise((ok, fail) => child.once('error', fail).once('close', ok));
  assert.equal(status, 0);
  assert.equal(received, Object.keys(objects).length + (mode === 'managed' ? 2 : 0));
  assert.equal(outstanding, 0);
  console.log(JSON.stringify({mode, delay, mbps, streamMbps, slots, requests: received, peak,
    bodyBytes: total, serviceMs: lastByte - first, serviceMbps: total * 0.008 / (lastByte - first)}));
} finally {
  server.closeAllConnections();
  server.close();
  rmSync(work, {recursive: true, force: true});
}
