import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { constants, copyFileSync, mkdirSync, mkdtempSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

// One-off research reproducer. Run on Windows with Node and the inbox tar.exe.
if (process.argv.length !== 3) {
  throw new Error('Usage: node docs/research/measure-cli-reads.mjs <release-cli.exe>');
}
const exe = path.resolve(process.argv[2]);
const evidenceRoot = fileURLToPath(new URL('../../target/engineering-research-20261129/', import.meta.url));
mkdirSync(evidenceRoot, { recursive: true });
const work = mkdtempSync(path.join(evidenceRoot, 'run-'));
const run = (command, args) => {
  const start = process.hrtime.bigint();
  const p = spawnSync(command, args, { cwd: work, windowsHide: true, maxBuffer: 96 * 1024 * 1024 });
  const ms = Number(process.hrtime.bigint() - start) / 1e6;
  if (p.error) throw p.error;
  assert.equal(p.status, 0, p.stderr.toString().slice(0, 1000) + p.stdout.toString().slice(0, 350));
  return { bytes: p.stdout.length, ms, stdout: p.stdout };
};
const cli = args => {
  const p = run(exe, [...args, '--json']);
  return { ms: p.ms, bytes: p.bytes, data: JSON.parse(p.stdout.toString()) };
};

function history(name, count, width) {
  const root = path.join(work, name);
  const dir = path.join(root, 'acquisition', 'tasks');
  mkdirSync(dir, { recursive: true });
  const body = 'x'.repeat(width);
  let inputBytes = 0;
  for (let i = 0; i < count; i++) {
    const id = 'history-' + i;
    const record = {
      schema_version: 1, recipe: { kind: 'url', request: { url: null, directory: '.', sha1: null } },
      facts: {
        execution: { activity: null, progress: null, failed_files: [], failed_files_dropped: 0, reason: null },
        task_id: id, execution_id: 'run-' + i, attempt: 1, kind: 'url', title: 'history', instance_id: null,
        created_unix_ms: i, updated_unix_ms: i, state: 'succeeded', phase: 'done', stages: [],
        network_bytes: 0, verified_bytes: null, total_bytes: null, total_bytes_complete: false,
        error: null, result: { content: body }, source_page: null, previous_attempts: [],
      },
      prepared_result: null, cancel_requested: false, owned_instance: null, cache: null,
    };
    const bytes = JSON.stringify(record);
    inputBytes += Buffer.byteLength(bytes);
    writeFileSync(path.join(dir, id + '.json'), bytes, { flag: 'wx' });
  }
  const preflight = cli(['tasks', 'list', '--data-dir', root]).data;
  assert.equal(preflight.tasks.length, count);
  assert.equal(preflight.issues.length, 0);
  assert(preflight.tasks.every(t => t.state === 'succeeded' && t.result.content.length === width));
  return { name, count, inputBytes, invoke() {
    const p = cli(['instance', 'list', '--data-dir', root]);
    assert.deepEqual(p.data.instances, []);
    assert.equal(p.data.issues?.length ?? 0, 0);
    return p;
  }};
}

const seed = path.join(work, 'jar-source');
mkdirSync(path.join(seed, 'assets'), { recursive: true });
writeFileSync(path.join(seed, 'fabric.mod.json'), JSON.stringify({
  schemaVersion: 1, id: 'research_fixture', name: 'Research fixture', version: '1.0.0'
}));
for (let i = 0; i < 128; i++) writeFileSync(path.join(seed, 'assets', i + '.txt'), 'sample');
const archive = path.join(work, 'mod.zip');
run('tar.exe', ['-a', '-cf', archive, '-C', seed, 'fabric.mod.json', 'assets']);

function mods(name, count) {
  const root = path.join(work, name);
  mkdirSync(root);
  const inst = cli(['instance', 'create', '--data-dir', root, '--name', 'Research', '--version', '1.20.1']).data;
  assert.match(inst.id, /^[a-zA-Z0-9_-]+$/);
  const dir = path.join(root, 'instances', inst.id, 'game', 'mods');
  mkdirSync(dir, { recursive: true });
  for (let i = 0; i < count; i++) copyFileSync(archive, path.join(dir, 'fixture-' + i + '.jar'), constants.COPYFILE_EXCL);
  return { name, count, inputBytes: count * statSync(archive).size, invoke() {
    const p = cli(['mods', 'list', '--data-dir', root, '--instance', inst.id]);
    assert.equal(p.data.rows.length, count);
    assert.equal(new Set(p.data.rows.map(r => r.row_id)).size, count);
    assert.equal(p.data.issues?.length ?? 0, 0);
    assert(p.data.rows.every(r => r.enabled && !r.issues?.length && r.metadata.mod_ids.includes('research_fixture')));
    return p;
  }};
}

const groups = [[history('h0', 0, 0), history('h192-small', 192, 0), history('h192-large', 192, 256 * 1024)],
  [mods('m0', 0), mods('m64', 64), mods('m512', 512)]];
const orders = [[0,1,2],[2,1,0],[1,2,0],[0,2,1],[2,0,1],[1,0,2]];
const results = {};
const samples = [];
for (const cases of groups) {
  for (const c of cases) {
    const p = c.invoke();
    results[c.name] = { count: c.count, inputBytes: c.inputBytes, stdoutBytes: p.bytes, runsMs: [] };
  }
  for (let round = 0; round < 12; round++) {
    for (const index of orders[round % orders.length]) {
      const c = cases[index];
      const p = c.invoke();
      assert.equal(p.bytes, results[c.name].stdoutBytes);
      const ms = Number(p.ms.toFixed(3));
      results[c.name].runsMs.push(ms);
      samples.push([round + 1, c.name, ms]);
    }
  }
}
for (const value of Object.values(results)) {
  const s = [...value.runsMs].sort((a,b) => a-b);
  value.medianMs = Number(((s[5]+s[6])/2).toFixed(3));
  value.rangeMs = [s[0],s.at(-1)];
}
const data = { measuredUtc: new Date().toISOString(), exeSha256: createHash('sha256').update(readFileSync(exe)).digest('hex'),
  exeBytes: statSync(exe).size, os: os.release(), cpu: os.cpus()[0].model, node: process.version,
  jarBytes: statSync(archive).size, orders, results, samples };
writeFileSync(path.join(work, 'results.json'), JSON.stringify(data,null,2), {flag:'wx'});
console.log(JSON.stringify({work,...data,samples:undefined}));
