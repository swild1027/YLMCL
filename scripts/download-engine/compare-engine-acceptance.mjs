import fs from 'node:fs';
import path from 'node:path';
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';

const [baselinePath, candidatePath, newOutput] = process.argv.slice(2);
const networkOnly = process.argv[5] === '--network-only';
if (!baselinePath || !candidatePath || !newOutput) {
  throw new Error('Usage: node compare-engine-acceptance.mjs baseline.exe candidate.exe new-output.json [--network-only]');
}
const output = path.resolve(newOutput);
const generated = output + '.generated';
if (fs.existsSync(output) || fs.existsSync(generated)) throw new Error('Output and generated directory must not exist');
const binaries = { baseline: path.resolve(baselinePath), candidate: path.resolve(candidatePath) };
const sha256 = file => createHash('sha256').update(fs.readFileSync(file)).digest('hex');
fs.mkdirSync(generated, { recursive: true });
const report = {
  schema_version: 1,
  protocol: 'Sequential paired release runs; alternating AB/BA; identical harness and registry resolutions',
  binary_sha256: Object.fromEntries(Object.entries(binaries).map(([name, file]) => [name, sha256(file)])),
  results: [],
};

async function run(build, suite, round) {
  const child = spawn(binaries[build], [suite, '1'], {
    windowsHide: true, shell: false,
    env: { ...process.env, TEMP: generated, TMP: generated },
    stdio: ['ignore', 'pipe', 'pipe'],
  });
  let stdout = '', stderr = '';
  child.stdout.setEncoding('utf8');
  child.stderr.setEncoding('utf8');
  child.stdout.on('data', chunk => { stdout += chunk; });
  child.stderr.on('data', chunk => { stderr += chunk; });
  const code = await new Promise((resolve, reject) => {
    child.once('error', reject);
    child.once('close', resolve);
  });
  if (code !== 0) {
    fs.writeFileSync(output + '.failure.log', stderr);
    throw new Error(`${build} ${suite} round ${round} exited ${code}; retained failure log`);
  }
  const rows = stdout.trim().split(/\r?\n/).filter(Boolean).map(JSON.parse);
  const metadata = rows.find(row => row.suite === 'metadata');
  if (!metadata) throw new Error('Missing source provenance');
  report.results.push({ build, suite, round, metadata, measurements: rows.filter(row => row.suite !== 'metadata') });
  // Keep completed evidence if a later case fails or is interrupted.
  fs.writeFileSync(output, JSON.stringify(report, null, 2) + '\n');
  if (build === 'candidate' && suite === 'network-caps') {
    const local = rows.find(row => row.suite === 'network_capped' && row.arm === 'guarded');
    const remote = rows.find(row => row.suite === 'network_remote_capped' && row.arm === 'remote-guarded');
    if (!local || !remote || local.decisions.some(d => d.action === 'ramp')) {
      throw new Error('The applied aggregate cap must suppress exploration');
    }
    if (!remote.decisions.some(d => d.action === 'backoff' && d.to <= 16)
      || remote.decisions.some(d => d.to > 32)) {
      throw new Error('A flat remote cap must finish the trial and restore the baseline budget');
    }
  }
  console.log(`${suite} ${round + 1}: ${build} passed`);
}

const cases = [
  ['sidecars-production', 20],
  ['inventory-production', 20],
  ['network-production', 3],
  ['network-caps', 3],
];
for (const [suite, count] of cases.filter(([suite]) => !networkOnly || suite.startsWith('network-'))) {
  for (let round = 0; round < count; round++) {
    for (const build of round % 2 ? ['candidate', 'baseline'] : ['baseline', 'candidate']) {
      await run(build, suite, round);
    }
  }
}

const groups = new Map();
for (const result of report.results) {
  for (const row of result.measurements) {
    const group = [result.build, row.suite, row.arm, row.sidecars ?? '', row.prefetch ?? ''].join('/');
    if (!groups.has(group)) groups.set(group, []);
    groups.get(group).push(row);
  }
}
function distribution(values) {
  values.sort((a, b) => a - b);
  const n = values.length;
  return { n, min: values[0], p50: values[Math.ceil(n * .5) - 1],
    ...(n >= 20 ? { p95: values[Math.ceil(n * .95) - 1] } : {}), max: values[n - 1] };
}
report.summaries = [...groups].map(([group, rows]) => ({
  group, elapsed_ms: distribution(rows.map(row => row.elapsed_ms)),
  ...(rows[0].downloading_to_planned_ms !== undefined
    ? { downloading_to_planned_ms: distribution(rows.map(row => row.downloading_to_planned_ms)) } : {}),
}));
report.complete = true;
fs.writeFileSync(output, JSON.stringify(report, null, 2) + '\n');
console.log('All paired acceptance measurements passed');
