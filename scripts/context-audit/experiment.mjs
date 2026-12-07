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
const codex = process.env.CODEX_APP_RUNTIME_CLI_PATH || 'codex';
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

async function implement(root, jobs) {
  for (let index = 0; index < jobs.length; index += 3) {
    await Promise.all(jobs.slice(index, index + 3).map(async j => {
      const prefix = path.join(j.record, 'implementation');
      const stats = await run(codex, [...options, '--sandbox', 'workspace-write',
        '-c', 'sandbox_workspace_write.network_access=false', '-m', 'gpt-6.2-sol',
        '-C', j.repo, '-'], j.repo, prefix, { input: task + '\n' });
      console.log(JSON.stringify({ index: j.index, id: j.id, ...stats }));
      git(j.repo, 'add', '-A');
      fs.writeFileSync(path.join(j.record, 'candidate.patch'), git(j.repo, 'diff', '--cached',
        '--no-ext-diff', '--no-renames', '--no-color', 'HEAD', '--'));
      git(j.repo, 'diff', '--cached', '--name-only', '-z').split('\x00').filter(Boolean)
        .forEach(f => { if (path.isAbsolute(f)) throw new Error('Unexpected diff path'); });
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
