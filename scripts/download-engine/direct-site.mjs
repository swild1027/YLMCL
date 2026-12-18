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

const [binary, input, mode, latency, rate, perStream = rate, parallel = '128', rawWidth = '128', metadata] = process.argv.slice(2);
const [delay, mbps, streamMbps, slots] = [latency, rate, perStream, parallel].map(Number);
assert(Number.isSafeInteger(+rawWidth) && +rawWidth >= 1 && +rawWidth <= 256);
assert(binary && input && ['raw', 'transfer', 'managed'].includes(mode));
assert(Number.isSafeInteger(delay) && delay >= 0 && delay <= 1000);
assert([mbps, streamMbps].every(n => Number.isFinite(n) && n >= 1 && n <= 10000));
assert(Number.isSafeInteger(slots) && slots >= 1 && slots <= 256);

const sha = value => createHash('sha1').update(value).digest('hex');
// Optional last argument for managed mode: a matching pinned version JSON.
// Retain the real virtual layout, but never request its URLs or serve its bytes.
const versions = new Map([
  ['832d95b9f40699d4961394dcf6cf549e65f15dc5', 'a21e1ded1a24ea1548dd8db0cf30b6acb02655a9'], // 1.12.2
  ['fba9f7833e858a1257d810d21a3a9e3c967f9077', 'f3c4aa96e12951cd2781b3e1c0e8ab82bf719cf2'], // 1.16.5
  ['1a561f13f2d007d968f01636e726bbb5aabbf01f', 'd31a2e85ae149dd1b1a7070b22cb8887892fda6c'], // 1.18.2
  ['2292e017e81a98caa46fcc0bea51b852e575ae4c', '8a45c6be38ac9486b04944bffcb96f8aae1b0649'], // 1.20.1
  ['eafaa9495030e6a333c5e815cd0973fefc9fd849', 'c4c8795153a0db26d8ed86561a12d546311da4d6'], // 1.21.1
  ['b71bae449192fbbe1582ff32fb3765edf0b9b0a8', '770572e819335b6c0a053f8378ad88eda189fc14'], // 1.6.4
  ['ed5d8789ed29872ea2ef1c348302b0c55e3f3468', '1863782e33ce7b584fc45b037325a1964e095d3e'], // 1.7.10
  ['d0b0c900ad6e7c1aab69cac41f2fe5130bbceac5', '0c8f43b28f837869c1e54a6aeb22c396a1548946'], // 26.3
]);
let layout, source;
function sizesFor(shape) {
  if (metadata) assert(mode === 'managed' && shape !== 'mods' && shape !== 'tiny');
  if (shape === 'mods') return Array(96).fill(2 * 1024 ** 2);
  if (shape === 'tiny') return Array(1024).fill(12 * 1024);
  // Only the sizes of unique objects are used. Do not serve the index or game data.
  const index = readFileSync(shape);
  assert([...versions.values()].includes(sha(index)));
  const parsed = JSON.parse(index);
  if (metadata) {
    const bytes = readFileSync(metadata);
    assert.equal(versions.get(sha(bytes)), sha(index));
    source = JSON.parse(bytes);
    layout = parsed;
  }
  const unique = new Map(Object.values(parsed.objects).map(o => [o.hash, o.size]));
  return Array.from(unique.values());
}
const objects = {};
const binaries = [];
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
let indexBody = { objects };
if (layout) {
  const generated = Object.values(objects);
  const entries = Object.values(layout.objects);
  const unique = new Map([...new Set(entries.map(o => o.hash))].map((hash, i) => [hash, generated[i]]));
  indexBody = {
    virtual: !!layout.virtual, map_to_resources: !!layout.map_to_resources,
    objects: Object.fromEntries(Object.entries(layout.objects).map(([key, o]) => [key, unique.get(o.hash)]))
  };
  // Only ordinary Windows x64 artifacts. No installers or native classifiers.
  const windows = library => {
    if (!library.rules) return true;
    let allowed = false;
    for (const rule of library.rules) {
      if (rule.os?.name && rule.os.name !== 'windows' || rule.os?.arch === 'x86') continue;
      allowed = rule.action === 'allow';
    }
    return allowed;
  };
  const libraries = source.libraries.filter(windows).map(l => l.downloads?.artifact?.size).filter(Boolean);
  for (const [i, n] of [source.downloads.client.size, ...libraries].entries()) {
    const body = Buffer.alloc(n, 45);
    body.writeUInt32LE(100000 + i);
    binaries.push([sha(body), n]);
    files.set('/g/' + i, body);
  }
} else {
  files.set('/client', Buffer.from('client'));
}
files.set('/index', Buffer.from(JSON.stringify(indexBody)));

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
  delete env.YLMCL_DIRECT_BINARIES;
  if (binaries.length) {
    env.YLMCL_DIRECT_BINARIES = join(work, 'binaries.json');
    writeFileSync(env.YLMCL_DIRECT_BINARIES, JSON.stringify(binaries));
  }
  for (const key of Object.keys(env)) if (/^(http|https|all|no)_proxy$/i.test(key)) delete env[key];
  Object.assign(env, {NO_PROXY: '*', TMP: work, TEMP: work, TMPDIR: work,
    YLMCL_DIRECT_PORT: String(server.address().port), YLMCL_DIRECT_MODE: mode,
    YLMCL_DIRECT_INDEX: index, YLMCL_RAW_WIDTH: rawWidth, YLMCL_INSTALL_TIMING: '1'});
  const child = spawn(resolve(binary), ['--ignored', '--exact', 'direct_site::measure', '--nocapture'],
    {env, windowsHide: true, stdio: ['ignore', 'inherit', 'inherit']});
  const status = await new Promise((ok, fail) => child.once('error', fail).once('close', ok));
  assert.equal(status, 0);
  assert.equal(received, Object.keys(objects).length + (mode === 'managed' ? 1 + Math.max(binaries.length, 1) : 0));
  assert.equal(outstanding, 0);
  console.log(JSON.stringify({mode, delay, mbps, streamMbps, slots, requests: received, peak,
    bodyBytes: total, serviceMs: lastByte - first, serviceMbps: total * 0.008 / (lastByte - first)}));
} finally {
  server.closeAllConnections();
  server.close();
  rmSync(work, {recursive: true, force: true});
}
