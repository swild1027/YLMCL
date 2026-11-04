#!/usr/bin/env node
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { Coordinator } from '../agents/coord.mjs';

const SOURCE_DIRECTORIES = ['agents/', 'crates/', 'docs/', 'fixtures/', 'frontend/', 'scripts/', '.github/'];
const SOURCE_FILES = new Set(['AGENTS.md', 'README.md', 'CONTRIBUTING.md', 'Cargo.toml', 'Cargo.lock', '.gitattributes', '.gitignore']);
const GENERATED = /(^|\/)(?:target|node_modules|dist|test-results|\.native-webview|\.native-release-webview|\.taste-skill|data-rust|webview)(?:\/|$)/i;
const PRIVATE = /(^|\/)(?:\.env(?:\..*)?|.*(?:credential|secret|token|private[._-]?key).*|.*\.(?:pem|pfx|p12|key|keystore))$/i;

export function isTransferableSource(name) {
  if (!name || name.includes('\\') || name.startsWith('/') || name.split('/').some(part => !part || part === '.' || part === '..' || part.toLowerCase() === '.git')) return false;
  if (GENERATED.test(name) || PRIVATE.test(name)) return false;
  if (name.startsWith('agents/')) return name.endsWith('.md') || /^agents\/[^/]+\/CURRENT\.json$/.test(name);
  return SOURCE_FILES.has(name) || SOURCE_DIRECTORIES.some(directory => name.startsWith(directory));
}

function git(cwd, args, input) {
  const result = spawnSync('git', args, {
    cwd, input, encoding: 'utf8', windowsHide: true, maxBuffer: 128 * 1024 * 1024,
    env: { ...process.env, GIT_OPTIONAL_LOCKS: '0', GIT_TERMINAL_PROMPT: '0' },
  });
  if (result.error) throw result.error;
  if (result.status !== 0) throw new Error(`Git ${args[0]} failed in ${cwd}; no error contents were copied`);
  return result.stdout;
}

function root(cwd) {
  return fs.realpathSync(git(cwd, ['rev-parse', '--show-toplevel']).trim());
}

function commonDirectory(cwd) {
  return fs.realpathSync(git(cwd, ['rev-parse', '--path-format=absolute', '--git-common-dir']).trim());
}

function relativeFiles(output) {
  return output.split('\0').filter(Boolean);
}

function sanitizeCheckpoints(source, target, importedAt) {
  const reset = [];
  for (const entry of fs.readdirSync(path.join(source, 'agents'), { withFileTypes: true })) {
    if (!entry.isDirectory()) continue;
    const filename = path.join(target, 'agents', entry.name, 'CURRENT.json');
    if (!fs.existsSync(filename)) continue;
    const state = JSON.parse(fs.readFileSync(filename, 'utf8').replace(/^\uFEFF/, ''));
    const hadSession = state.session !== null;
    if (hadSession) {
      state.session = null;
      reset.push(entry.name);
    }
    state.handoff = {
      ...state.handoff,
      worktree_snapshot: { imported_at: importedAt, active_session_not_transferred: hadSession },
      summary: `本地 worktree 快照；活动会话不跨目录迁移。${state.handoff.summary}`,
    };
    state.working_copy.attribution = `本地 worktree 快照；原 owner 与集成关系须重新核对。${state.working_copy.attribution}`;
    fs.writeFileSync(filename, JSON.stringify(state, null, 2) + '\n');
  }
  return reset;
}

export function bootstrapWorktree({ source, target, plan = false }) {
  source = root(path.resolve(source));
  target = root(path.resolve(target));
  if (source === target) throw new Error('Source and target must be different worktrees');
  if (commonDirectory(source) !== commonDirectory(target)) throw new Error('Target must belong to the same Git repository');
  const head = git(source, ['rev-parse', 'HEAD']).trim();
  if (git(target, ['rev-parse', 'HEAD']).trim() !== head) throw new Error('Target HEAD must exactly match the source HEAD');
  if (git(target, ['status', '--porcelain', '--untracked-files=all']).trim()) {
    throw new Error('Target worktree must be clean; existing changes are never overwritten');
  }

  const tracked = relativeFiles(git(source, ['diff', '--name-only', '-z', 'HEAD', '--']));
  const patch = git(source, ['diff', '--binary', 'HEAD', '--']);
  const untracked = relativeFiles(git(source, ['ls-files', '--others', '--exclude-standard', '-z']));
  const copied = untracked.filter(isTransferableSource).sort();
  const digest = () => {
    const hash = crypto.createHash('sha256').update(patch);
    for (const name of copied) hash.update(name).update('\0').update(fs.readFileSync(path.join(source, name))).update('\0');
    return hash.digest('hex');
  };
  if (patch) git(target, ['apply', '--check', '--whitespace=nowarn', '-'], patch);
  for (const name of copied) {
    const sourcePath = path.join(source, name);
    const stat = fs.lstatSync(sourcePath);
    if (!stat.isFile() || stat.isSymbolicLink()) throw new Error(`Only regular source files can be copied: ${name}`);
  }
  const base = {
    schema_version: 1,
    source,
    target,
    head,
    tracked_files: tracked.length,
    copied_files: copied,
    skipped_untracked_files: untracked.length - copied.length,
    snapshot_sha256: digest(),
  };
  if (plan) return { ...base, mode: 'plan', files_written: 0 };

  if (patch) git(target, ['apply', '--whitespace=nowarn', '-'], patch);
  for (const name of copied) {
    const destination = path.join(target, name);
    fs.mkdirSync(path.dirname(destination), { recursive: true });
    fs.copyFileSync(path.join(source, name), destination, fs.constants.COPYFILE_EXCL);
  }
  if (git(source, ['diff', '--binary', 'HEAD', '--']) !== patch || digest() !== base.snapshot_sha256) {
    throw new Error('Source changed during bootstrap; inspect the partial target snapshot without discarding changes');
  }
  const importedAt = new Date().toISOString();
  const sessionsReset = sanitizeCheckpoints(source, target, importedAt);
  const coordination = new Coordinator(target).check();
  const manifest = {
    ...base,
    mode: 'bootstrap',
    sessions_reset: sessionsReset,
    coordination,
    note: 'Local snapshot only. Coordination is not a cross-worktree lock; ignored files and credentials were not copied.',
  };
  const output = path.join(target, 'target', 'ai-worktree', 'bootstrap.json');
  fs.mkdirSync(path.dirname(output), { recursive: true });
  fs.writeFileSync(output, JSON.stringify(manifest, null, 2) + '\n', { flag: 'wx' });
  return manifest;
}

function cli(args) {
  let source = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
  let target;
  let plan = false;
  for (let i = 0; i < args.length; i++) {
    if (args[i] === '--source' && i + 1 < args.length) source = path.resolve(args[++i]);
    else if (args[i] === '--target' && i + 1 < args.length) target = path.resolve(args[++i]);
    else if (args[i] === '--plan') plan = true;
    else throw new Error('Usage: node scripts/worktree-bootstrap.mjs --target <clean-linked-worktree> [--source <canonical-worktree>] [--plan]');
  }
  if (!target) throw new Error('Missing --target; an existing clean linked worktree is required');
  return bootstrapWorktree({ source, target, plan });
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    process.stdout.write(JSON.stringify(cli(process.argv.slice(2)), null, 2) + '\n');
  } catch (error) {
    process.stderr.write(error.message + '\n');
    process.exitCode = 1;
  }
}
