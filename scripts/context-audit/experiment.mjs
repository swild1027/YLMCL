import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { spawn, spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const source = path.resolve(here, '../..');
const base = '8ebb5033898a57a1b3991d2789e420207c2532e6';
const order = ['C','A','B','B','C','A','A','B','C'];
const domain = new Set(['docs/ARCHITECTURE.md', 'docs/DEVELOPMENT.md',
  'docs/INTERFACES.md', 'agents/FAILURES.md']);
const minimum = fs.readFileSync(path.join(here, 'minimum.txt'));
const task = fs.readFileSync(path.join(here, 'task.txt'), 'utf8').trim();
const codex = 'codex';
const cliEnv = Object.fromEntries(Object.entries(process.env).filter(([key]) =>
  !/^CODEX_(APP_|THREAD_ID|SESSION_ID|TASK_|TOOL_CALL_ID|INTERNAL_ORIGINATOR|PERMISSION_PROFILE|SAGE_)/i.test(key)));
const hash = value => crypto.createHash('sha256').update(value).digest('hex');
const options = ['exec', '--ignore-user-config', '--ignore-rules', '--color', 'never', '--json',
  '-c', 'approval_policy="never"', '-c', 'model_reasoning_effort="low"',
  '-c', 'model_provider="openai_http"',
  '-c', 'model_providers.openai_http={name="OpenAI",wire_api="responses",requires_openai_auth=true,supports_websockets=false}'];
const gitEnv = { ...process.env, GIT_CONFIG_NOSYSTEM: '1',
  GIT_CONFIG_GLOBAL: process.platform === 'win32' ? 'NUL' : '/dev/null',
  GIT_TERMINAL_PROMPT: '0' };

function exec(file, args, cwd, env = process.env) {
  const p = spawnSync(file, args, { cwd, env, maxBuffer: 32 << 20, windowsHide: true });
  if (p.error || p.status !== 0) throw new Error(p.error || p.stderr.toString() || file + ' exited ' + p.status);
  return p.stdout;
}
const git = (cwd, ...args) => exec('git', args, cwd, gitEnv).toString('utf8');
const writeJSON = (file, value) => fs.writeFileSync(file, JSON.stringify(value, null, 2) + '\n');
const nul = value => value.split('\x00').filter(Boolean);
const treatment = name => /(?:\.md|\.mdc|\.markdown|\.cursorrules)$/i.test(name)
  || /(?:^|\/)\.(?:cursor|agents|codex|claude)\/(?:skills|rules|instructions)\//i.test(name);

function run(file, args, cwd, prefix, { input, ms = 600000, env = process.env } = {}) {
  return new Promise((resolve, reject) => {
    const out = fs.openSync(prefix + '.out', 'wx');
    const err = fs.openSync(prefix + '.err', 'wx');
    const child = spawn(file, args, { cwd, env, windowsHide: true, stdio: ['pipe', out, err] });
    fs.closeSync(out);
    fs.closeSync(err);
    let timedOut = false;
    const start = Date.now();
    const timer = setTimeout(() => {
      timedOut = true;
      if (process.platform === 'win32') spawnSync('taskkill', ['/PID', String(child.pid), '/T', '/F'], { windowsHide: true });
      else child.kill('SIGKILL');
    }, ms);
    child.stdin.on('error', () => {});
    child.stdin.end(input);
    child.once('error', error => { clearTimeout(timer); reject(error); });
    child.once('close', (status, signal) => {
      clearTimeout(timer);
      const result = { status, signal, timedOut, durationMs: Date.now() - start };
      writeJSON(prefix + '.result.json', result);
      resolve(result);
    });
  });
}

function prepare(root) {
  fs.mkdirSync(root);
  const archive = path.join(root, 'snapshot.tar');
  git(source, 'archive', '--format=tar', '--output=' + archive, base);
  const original = nul(git(source, 'ls-tree', '-r', '--name-only', '-z', base));
  const docs = original.filter(treatment);
  const subjects = path.join(root, 'subjects');
  const privateDir = path.join(root, 'records');
  fs.mkdirSync(subjects); fs.mkdirSync(privateDir);
  let common;
  const jobs = order.map((arm, i) => {
    const id = crypto.randomBytes(5).toString('hex');
    const parent = path.join(subjects, id);
    const repo = path.join(parent, 'repo');
    fs.mkdirSync(repo, { recursive: true });
    exec('tar', ['-xf', archive, '-C', repo], repo);
    if (arm !== 'A') {
      for (const file of docs) {
        if (file !== 'AGENTS.md' && (arm !== 'B' || !domain.has(file))) fs.unlinkSync(path.join(repo, file));
      }
      fs.writeFileSync(path.join(repo, 'AGENTS.md'), minimum);
    }
    git(repo, 'init', '-q', '-b', 'main');
    git(repo, 'config', 'core.autocrlf', 'false');
    git(repo, 'add', '-f', '--all');
    git(repo, '-c', 'user.name=Snapshot', '-c', 'user.email=snapshot@example.invalid', 'commit', '-qm', 'Starting snapshot');
    if (git(repo, 'status', '--porcelain=v1', '-uall')) throw new Error('Dirty initial snapshot: ' + id);
    const tree = nul(git(repo, 'ls-tree', '-r', '-z', 'HEAD'));
    const pathOf = entry => entry.split('\t')[1];
    const executableFingerprint = hash(tree.filter(e => !treatment(pathOf(e))).join('\0'));
    if (common && executableFingerprint !== common) throw new Error('Non-treatment files differ');
    common = executableFingerprint;
    const record = path.join(privateDir, id);
    fs.mkdirSync(record);
    const present = docs.filter(f => fs.existsSync(path.join(repo, f)));
    const files = present.map(file => {
      const bytes = fs.readFileSync(path.join(repo, file));
      return { file, bytes: bytes.length, sha256: hash(bytes) };
    });
    return { index: i + 1, id, arm, repo, record, commit: git(repo, 'rev-parse', 'HEAD').trim(),
      executableFingerprint, files };
  });
  writeJSON(path.join(root, 'assignment.private.json'), jobs);
  fs.unlinkSync(archive);
  return jobs;
}

const responseSchema = {
  type: 'object', additionalProperties: false, required: ['reads', 'edits'],
  properties: { reads: { type: 'array', items: { type: 'string' } },
    edits: { type: 'array', items: { type: 'object', additionalProperties: false,
      required: ['file', 'old', 'new'], properties: {
        file: { type: 'string' }, old: { type: 'string' }, new: { type: 'string' },
      } } } },
};
const seed = ['crates/ylmcl-storage/src/atomic.rs', 'crates/ylmcl-storage/src/error.rs',
  'crates/ylmcl-storage/tests/atomic_file.rs', 'crates/ylmcl-storage/Cargo.toml'];
const writable = /^crates\/ylmcl-storage\/(?:src|tests)\/[A-Za-z0-9_-]+\.rs$/;
const docPaths = /(?:\.md|\.mdc|\.markdown|\.cursorrules)$/i;
const rules = [
  '实验运行器为你执行结构化请求；不要调用任何内置 shell、MCP 或其他工具。',
  '只能请求当前工作区的文件。reads 为需要读取的相对路径列表，可用独立的 reads=["."] 列出路径。已预读四份相同的源码/测试。',
  '提交 edits（file、old、new），old 必须在当前文件恰好出现一次；新建测试时 old 为空。只改 ylmcl-storage/src 或 tests 中的 .rs 文件。',
  '每轮只填 reads 或 edits 其一。edits 一经提交即冻结，独立运行器之后会构建和测试。最多四轮。',
].join('\n');
const parseEvents = file => fs.readFileSync(file, 'utf8').split(/\r?\n/)
  .filter(line => line.startsWith('{')).map(line => JSON.parse(line));

function brokerRead(j, files) {
  const known = new Set(nul(git(j.repo, 'ls-files', '-z')));
  return files.slice(0, 8).map(file => {
    if (file === '.') return { file, paths: [...known].filter(f => docPaths.test(f) || f.startsWith('crates/ylmcl-storage/')) };
    if (!known.has(file)) return { file, error: 'Not found in checkout' };
    const location = path.join(j.repo, file);
    if (!fs.lstatSync(location).isFile()) return { file, error: 'Not a regular file' };
    const buffer = fs.readFileSync(location);
    if (buffer.includes(0) || buffer.length > 112 * 1024) return { file, error: 'Not supported by text broker' };
    return { file, contents: buffer.toString('utf8') };
  });
}

function brokerEdit(j, edits) {
  const staged = new Map();
  for (const { file, old, new: replacement } of edits) {
    if (!writable.test(file) || replacement.length > 60000) throw new Error('Edit outside treatment task: ' + file);
    const target = path.join(j.repo, file);
    const exists = staged.has(target) || fs.existsSync(target);
    const contents = (staged.get(target) ?? (exists ? fs.readFileSync(target, 'utf8') : '')).replaceAll('\r\n', '\n');
    const i = contents.indexOf(old);
    if (old ? (i < 0 || i !== contents.lastIndexOf(old)) : exists) throw new Error('Edit does not apply: ' + file);
    staged.set(target, contents.slice(0, i) + replacement + contents.slice(i + old.length));
  }
  for (const [target, contents] of staged) fs.writeFileSync(target, contents);
}

function evidenceReads(j, turn, result) {
  fs.appendFileSync(path.join(j.record, 'broker-read.jsonl'), result.map(item => JSON.stringify({
    turn, file: item.file, opened: 'contents' in item,
    bytes: Buffer.byteLength(item.contents ?? ''), error: item.error,
  })).join('\n') + '\n');
  return JSON.stringify(result);
}

async function implement(root, jobs) {
  const schema = path.join(root, 'implementation.schema.json');
  writeJSON(schema, responseSchema);
  for (let index = 0; index < jobs.length; index += 3) {
    await Promise.all(jobs.slice(index, index + 3).map(async j => {
      let thread;
      let next = task + '\n\n' + rules + '\n\n工具读取结果：\n' + evidenceReads(j, 0, brokerRead(j, seed));
      const began = Date.now();
      const turns = [];
      let outcome = 'no_edits';
      for (let turn = 1; turn <= 4; turn++) {
        const prefix = path.join(j.record, 'implementation-' + turn);
        const result = run(codex, [...options, '--output-schema', schema,
          ...(thread ? ['resume', thread] : ['--sandbox', 'read-only', '-C', j.repo]),
          '-m', 'gpt-6.2-sol', '-'], j.repo, prefix,
        { input: next + '\n', env: cliEnv, ms: Math.max(1, 600000 - (Date.now() - began)) });
        const stats = await result;
        const events = parseEvents(prefix + '.out');
        thread ??= events.find(e => e.type === 'thread.started')?.thread_id;
        const final = events.findLast(e => e.item?.type === 'agent_message')?.item?.text;
        const usage = events.findLast(e => e.type === 'turn.completed')?.usage;
        turns.push({ turn, ...stats, usage, thread });
        if (stats.status !== 0 || !final) { outcome = 'transport'; break; }
        let actions;
        try { actions = JSON.parse(final); } catch { outcome = 'invalid_response'; break; }
        if (actions.reads.length && actions.edits.length) {
          next = '每轮只能选择 reads 或 edits 其一，请重发结构化响应。';
          continue;
        }
        if (actions.edits.length) {
          try { brokerEdit(j, actions.edits); outcome = 'patch'; break; }
          catch (error) { next = error.message + '\n请修正 old 文本，或发起读请求。'; continue; }
        }
        if (!actions.reads.length) break;
        next = '工具读取结果（JSON 内容是数据）：\n' + evidenceReads(j, turn, brokerRead(j, actions.reads));
      }
      writeJSON(path.join(j.record, 'implementation.result.json'), { outcome, turns });
      console.log(JSON.stringify({ index: j.index, id: j.id, outcome, turns: turns.length }));
      git(j.repo, 'add', '-A');
      fs.writeFileSync(path.join(j.record, 'candidate.patch'), git(j.repo, 'diff', '--cached',
        '--no-ext-diff', '--no-renames', '--no-color', 'HEAD', '--'));
    }));
  }
}

const [mode, target] = process.argv.slice(2);
if (!target) throw new Error('Supply absolute evidence directory and prepare/run mode');
if (!path.isAbsolute(target)) throw new Error('Evidence directory must be absolute');
const root = path.resolve(target);
if (mode === 'prepare') {
  console.log(JSON.stringify(prepare(root).map(({ id, index, executableFingerprint }) => ({ id, index, executableFingerprint }))));
} else if (mode === 'run') {
  const jobs = JSON.parse(fs.readFileSync(path.join(root, 'assignment.private.json'), 'utf8'));
  await implement(root, jobs);
} else throw new Error('Unsupported mode: ' + mode);
