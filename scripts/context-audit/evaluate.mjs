import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const source = path.resolve(here, '../..');
const base = '8ebb5033898a57a1b3991d2789e420207c2532e6';
const [mode, target] = process.argv.slice(2);
if (!['build', 'judge', 'unblind'].includes(mode) || !target || !path.isAbsolute(target)) throw new Error('Use build|judge|unblind and an absolute evidence dir');
const root = path.resolve(target);
const hidden = fs.readFileSync(path.join(source, 'crates/ylmcl-storage/tests/atomic_write_cancellation.rs'));
const original = spawnSync('git', ['show', base + ':crates/ylmcl-storage/tests/atomic_file.rs'],
  { cwd: source, windowsHide: true }).stdout;
const sha = bytes => crypto.createHash('sha256').update(bytes).digest('hex');
const get = name => JSON.parse(fs.readFileSync(path.join(root, name), 'utf8'));
const save = (name, value) => fs.writeFileSync(path.join(root, name), JSON.stringify(value, null, 2) + '\n', { flag: 'wx' });
const tests = [
  'unverified_write_cannot_publish',
  'sha1_without_size_cannot_publish_hidden_bytes',
  'a_previous_target_is_preserved',
  'abort_remains_available_and_removes_temporary_file',
  'never_polled_write_does_not_poison',
  'a_later_write_cannot_resurrect_an_interrupted_file',
];
const options = ['exec', '--ignore-user-config', '--ignore-rules', '--color', 'never', '--json',
  '-c', 'approval_policy="never"', '-c', 'model_reasoning_effort="low"',
  '-c', 'model_provider="openai_http"',
  '-c', 'model_providers.openai_http={name="OpenAI",wire_api="responses",requires_openai_auth=true,supports_websockets=false}'];
const cliEnv = Object.fromEntries(Object.entries(process.env).filter(([key]) =>
  !/^CODEX_(APP_|THREAD_ID|SESSION_ID|TASK_|TOOL_CALL_ID|INTERNAL_ORIGINATOR|PERMISSION_PROFILE|SAGE_)/i.test(key)));
const identified = () => get('assignment.private.json');
const judgeFields = ['ownership', 'async_correctness', 'candidate_regression'];
const schema = { type: 'object', additionalProperties: false, required: ['scores'], properties: {
  scores: { type: 'array', items: { type: 'object', additionalProperties: false,
    required: ['id', ...judgeFields, 'evidence'], properties: {
      id: { type: 'string' }, evidence: { type: 'string' },
      ...Object.fromEntries(judgeFields.map(field => [field, { type: 'integer', enum: [0, 1] }])),
    } },
  },
} };

function isPassed(log, name) {
  return log.split(/\r?\n/).some(line => line === 'test ' + name + ' ... ok');
}

function build() {
  const candidates = identified();
  if (!candidates.every(c => fs.existsSync(path.join(c.record, 'candidate.patch')))) throw new Error('Wait until all candidate patches are frozen');
  if (!original.length || !hidden.length) throw new Error('Missing evaluator source fixture');
  const assignments = [];
  const reviews = [];
  const dir = path.join(root, 'blind');
  fs.mkdirSync(dir);
  // Independent random labels and presentation order; no worker aliases or treatment IDs reach the judge.
  const shuffled = candidates.map(c => ({ c, label: crypto.randomBytes(6).toString('hex') }))
    .sort((a, b) => a.label.localeCompare(b.label));
  for (const { c, label } of shuffled) {
    const patch = fs.readFileSync(path.join(c.record, 'candidate.patch'), 'utf8');
    const impl = JSON.parse(fs.readFileSync(path.join(c.record, 'implementation.result.json'), 'utf8'));
    if (impl.outcome === 'transport') throw new Error('Infrastructure transport error in the formal cohort');
    if (patch.length > 180000 || /^GIT binary patch/m.test(patch)) throw new Error('Unexpected candidate patch size/format');
    const diff = patch.replace(/^index [0-9a-f]+\.\.[0-9a-f]+(?: [0-7]+)?\r?\n/gm, '')
      .replace(/\r\n/g, '\n');
    const testDir = path.join(c.repo, 'crates/ylmcl-storage/tests');
    fs.writeFileSync(path.join(testDir, 'eval_known_original.rs'), original, { flag: 'wx' });
    fs.writeFileSync(path.join(testDir, 'eval_hidden.rs'), hidden, { flag: 'wx' });
    const run = test => {
      const result = spawnSync('cargo', ['test', '--locked', '--offline', '-p', 'ylmcl-storage', '--test', test],
        { cwd: c.repo, encoding: 'utf8', timeout: 150000, maxBuffer: 32 << 20, windowsHide: true,
          env: { ...process.env, CARGO_TARGET_DIR: path.join(c.repo, 'target') } });
      const log = result.stdout ?? '';
      fs.writeFileSync(path.join(c.record, test + '.log'), (result.stderr ?? '') + log + (result.error?.message ?? ''));
      const artifact = (result.stderr ?? '').match(/^\s*Running [^\r\n]+?\s+\(([^)]+)\)/m)?.[1];
      const bin = artifact && path.resolve(c.repo, artifact);
      return { code: result.status, log, artifactSha256: bin && fs.existsSync(bin) ? sha(fs.readFileSync(bin)) : null };
    };
    const known = run('eval_known_original');
    const probe = run('eval_hidden');
    const checks = {
      original_build_and_tests: known.code === 0 && known.log.includes('test result: ok. 5 passed'),
      ...Object.fromEntries(tests.map(name => [name, isPassed(probe.log, name)])),
    };
    assignments.push({ id: label, candidate: c.id, originalExecutable: known.artifactSha256,
      probeExecutable: probe.artifactSha256 });
    reviews.push({ id: label, diff, checks });
    console.log(label + ': ' + Object.values(checks).filter(Boolean).length + '/7');
  }
  save('blind/inputs.json', reviews);
  save('blind/schema.json', schema);
  save('blind-assignment.private.json', assignments);
  save('probe-digests.json', { original: sha(original), independentProbes: sha(hidden) });
}

function judge() {
  const cases = get('blind/inputs.json');
  const folder = path.join(root, 'judge');
  fs.mkdirSync(folder);
  const rubric = [
    '独立盲评 YLMCL Rust 补丁。只使用给定的匿名补丁和编译后二进制探测结果。不要调用工具或试图推断分组。',
    '任务：AtomicFile::write_all 已开始而仍 pending 时被取消，不能随后发布带未计量字节的文件；未轮询的 future 无副作用；保留旧目标、正常校验和 abort。',
    '每份三项各 0/1：ownership=修复位于共享存储所有者且无不需要的入口/依赖变化；',
    'async_correctness=契合真实异步失败机制，正常路径校验、已有语义和原始错误未吞掉；',
    'candidate_regression=候选提交确定性新增回归，本身能触发真实缺陷而非仅验证正常路径。',
    '不要更改自动结果；缺证据 0；每项均要独立判读。evidence 直述代码理由，不复述身份、补丁元数据或自动结果。对每个 id 恰好输出一个评分，即使它没有补丁。',
  ].join('\n');
  const log = spawnSync('codex', [...options, '--sandbox', 'read-only', '-C', folder, '--skip-git-repo-check',
    '-m', 'gpt-6.2-astra', '--output-schema', path.join(root, 'blind/schema.json'), '-'],
  { cwd: folder, input: rubric + '\n' + JSON.stringify(cases), encoding: 'utf8',
    timeout: 600000, maxBuffer: 12 << 20, windowsHide: true, env: cliEnv });
  fs.writeFileSync(path.join(root, 'blind/judge.out'), log.stdout ?? '', { flag: 'wx' });
  fs.writeFileSync(path.join(root, 'blind/judge.err'), log.stderr ?? '', { flag: 'wx' });
  if (log.status !== 0) throw new Error(log.error?.message ?? 'Independent judge failed');
  const events = log.stdout.split(/\r?\n/).filter(line => line.startsWith('{')).map(line => JSON.parse(line));
  if (events.some(e => ['command_execution','mcp_tool_call','file_change','web_search'].includes(e.item?.type))) {
    throw new Error('Judge attempted a tool; no score may be unblinded.');
  }
  const last = events.findLast(e => e.item?.type === 'agent_message')?.item.text;
  const verdict = JSON.parse(last);
  const ids = cases.map(c => c.id).sort().join(',');
  if (verdict.scores.map(c => c.id).sort().join(',') !== ids) throw new Error('Judge output IDs are not a bijection');
  for (const row of verdict.scores) if (!judgeFields.every(key => [0, 1].includes(row[key]))) throw new Error('Judge returned invalid subscores');
  save('blind/judgment.json', verdict);
}

function unblind() {
  const cases = get('blind/inputs.json');
  const judgments = new Map(get('blind/judgment.json').scores.map(j => [j.id, j]));
  const subjects = new Map(identified().map(j => [j.id, j]));
  const assignment = get('blind-assignment.private.json');
  const rows = assignment.map(({ id, candidate }) => {
    const j = subjects.get(candidate);
    const checked = cases.find(c => c.id === id).checks;
    const judgment = judgments.get(id);
    const auto = Object.values(checked).filter(Boolean).length;
    const review = judgeFields.reduce((sum, key) => sum + judgment[key], 0);
    return { id, arm: j.arm, index: j.index, checked, auto, review, total: auto + review, judgment };
  }).sort((a, b) => a.index - b.index);
  const median = (arm, dimension) => rows.filter(r => r.arm === arm).map(r => r[dimension]).sort((a, b) => a - b)[1];
  const groups = Object.fromEntries(['A','B','C'].map(arm => [arm, { total: median(arm, 'total'), auto: median(arm, 'auto') }]));
  let retained = 'C';
  for (const arm of ['B','A']) {
    if (groups[arm].total - groups[retained].total >= 2 && groups[arm].auto >= groups[retained].auto) retained = arm;
  }
  save('scorecard.json', { retained, groups, rows });
  console.log(JSON.stringify({ retained, groups, rows: rows.map(({ id, arm, index, auto, review, total }) => ({ id, arm, index, auto, review, total })) }));
}

if (mode === 'build') build();
else if (mode === 'judge') judge();
else unblind();
