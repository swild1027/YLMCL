#!/usr/bin/env node
// Audit worktrees and remove allowlisted, reproducible artifacts on explicit request.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawnSync } from 'node:child_process';

const cargoTargets = ['target', 'desktop-gpui/target', 'frontend/src-tauri/target'];
const buildProfiles = ['debug', 'release', 'tmp'];
const artifacts = [
  ...cargoTargets.flatMap(base => buildProfiles.map(profile => [`${base}/${profile}`, 'build'])),
  ['frontend/node_modules', 'dependencies'],
  ['frontend/dist', 'build'],
  ['frontend/tsconfig.tsbuildinfo', 'build'],
  ['frontend/src-tauri/gen/schemas', 'build'],
  ['.serena/cache', 'index'],
];
const testOutputs = [
  ...cargoTargets.flatMap(base => ['nextest', 'test-tmp'].map(name => [`${base}/${name}`, 'test-output'])),
  ['frontend/test-results', 'test-output'],
];

const fold = value => process.platform === 'win32' ? value.toLowerCase() : value;
const sameLocation = (left, right) => fold(path.resolve(left)) === fold(path.resolve(right));

// Check each path component before resolving the next. Even an in-tree junction
// must not alias a different artifact or non-artifact directory.
function localPath(root, relative) {
  const parts = relative.split('/');
  if (parts.some(part => !part || part === '.' || part === '..' || /[:\\]/.test(part))) {
    throw new Error(`Invalid artifact path: ${relative}`);
  }
  let location = root;
  let stat;
  for (const part of parts) {
    location = path.join(location, part);
    try {
      stat = fs.lstatSync(location);
    } catch (error) {
      if (error.code === 'ENOENT') return null;
      throw error;
    }
    if (stat.isSymbolicLink() || !sameLocation(fs.realpathSync.native(location), location)) {
      throw new Error(`Refusing link or aliased path: ${location}`);
    }
  }
  return { location, stat };
}

function customCargoArtifacts(root) {
  const target = localPath(root, 'target');
  if (!target?.stat.isDirectory()) return [];
  return fs.readdirSync(target.location, { withFileTypes: true })
    .filter(entry => entry.isDirectory()
      && localPath(root, `target/${entry.name}/CACHEDIR.TAG`)?.stat.isFile()
      && localPath(root, `target/${entry.name}/.rustc_info.json`)?.stat.isFile())
    .flatMap(entry => buildProfiles.map(profile => [`target/${entry.name}/${profile}`, 'build']));
}

function inventory(location, stat, allowPackageLinks) {
  let bytes = 0;
  let latest = stat.mtimeMs;
  const visit = (current, info) => {
    latest = Math.max(latest, info.mtimeMs);
    if (info.isSymbolicLink()) {
      // pnpm creates junctions in node_modules. Node removes the link itself,
      // not its destination; all other artifact classes disallow links.
      if (!allowPackageLinks) throw new Error(`Refusing nested link: ${current}`);
    } else if (info.isFile()) bytes += info.size;
    else if (info.isDirectory()) {
      if (!sameLocation(fs.realpathSync.native(current), current)) throw new Error(`Refusing aliased directory: ${current}`);
      for (const name of fs.readdirSync(current)) {
        if (name.toLowerCase() === '.git') throw new Error(`Refusing nested Git checkout: ${current}`);
        const child = path.join(current, name);
        visit(child, fs.lstatSync(child));
      }
    } else throw new Error(`Not a regular artifact: ${current}`);
  };
  visit(location, stat);
  return { bytes, latest };
}

export function parseWorktrees(text) {
  const entries = [];
  const nul = text.includes('\0');
  for (const block of text.split(nul ? '\0\0' : /\r?\n\r?\n/)) {
    if (!block.trim()) continue;
    const lines = block.split(nul ? '\0' : /\r?\n/);
    const location = lines.find(line => line.startsWith('worktree '))?.slice(9);
    const head = lines.find(line => line.startsWith('HEAD '))?.slice(5);
    if (!location || !head) throw new Error('Invalid git worktree record');
    entries.push({
      path: location,
      head,
      branch: lines.find(line => line.startsWith('branch '))?.slice(7) ?? null,
      detached: lines.includes('detached'),
      locked: lines.some(line => line === 'locked' || line.startsWith('locked ')),
      prunable: lines.some(line => line.startsWith('prunable')),
    });
  }
  return entries;
}

export function parseArgs(args) {
  const options = { apply: false, olderThanDays: 1 };
  for (let index = 0; index < args.length; index++) {
    if (args[index] === '--apply') options.apply = true;
    else if (args[index] === '--current') options.current = true;
    else if (args[index] === '--include-test-output') options.testOutput = true;
    else if (args[index] === '--older-than-days' && index + 1 < args.length) {
      const age = args[++index];
      options.olderThanDays = Number(age);
      if (!age.trim() || !Number.isFinite(options.olderThanDays) || options.olderThanDays < 0) {
        throw new Error('--older-than-days requires a non-negative number');
      }
    } else throw new Error(`Unknown argument: ${args[index]}`);
  }
  return options;
}

export function cleanWorktreeArtifacts(worktree, options = {}) {
  if (worktree.prunable || worktree.locked) return [];
  const age = options.olderThanDays ?? 1;
  const cutoff = age === 0 ? Infinity : (options.now ?? Date.now()) - age * 86_400_000;
  const root = fs.realpathSync.native(worktree.path);
  const candidates = new Map([...artifacts, ...(options.testOutput ? testOutputs : [])]);
  const customErrors = [];
  try {
    for (const [relative, kind] of customCargoArtifacts(root)) candidates.set(relative, kind);
  } catch (error) {
    customErrors.push({ path: 'target', eligible: false, removed: false, reason: error.message });
  }
  const tracked = git(root, ['ls-files', '--cached', '-z']).stdout.split('\0').filter(Boolean).map(fold);
  const paths = [...candidates.keys()];
  const ignoredResult = git(root, ['check-ignore', '-z', '--stdin'], {
    input: paths.join('\0') + '\0', allowed: [0, 1],
  });
  const ignored = new Set(ignoredResult.stdout.split('\0'));
  const inScope = options.current || (!worktree.isPrimary && worktree.clean && worktree.merged);
  const plan = [...candidates].flatMap(([relative, kind]) => {
    const item = { path: relative, kind, eligible: false, removed: false };
    try {
      const target = localPath(root, relative);
      if (!target) return [];
      const key = fold(relative);
      if (tracked.some(file => file === key || file.startsWith(key + '/'))) item.reason = 'Contains tracked files';
      else if (!ignored.has(relative)) item.reason = 'Not ignored by Git';
      else if (relative.endsWith('.tsbuildinfo') ? !target.stat.isFile() : !target.stat.isDirectory()) {
        item.reason = 'Unexpected artifact type';
      } else {
        const { bytes, latest } = inventory(target.location, target.stat, kind === 'dependencies');
        item.bytes = bytes;
        item.mtime = new Date(latest).toISOString();
        if (!inScope) item.reason = 'Not a clean merged linked worktree; use --current for an intentional cleanup';
        else if (latest > cutoff) item.reason = 'Newer than the requested age';
        else item.eligible = true;
      }
    } catch (error) {
      item.reason = error.message;
    }
    return [item];
  });
  if (options.apply) for (const item of plan) {
    if (!item.eligible) continue;
    try {
      const target = localPath(root, item.path);
      if (!target) continue;
      fs.rmSync(target.location, { recursive: target.stat.isDirectory(), maxRetries: 3, retryDelay: 100 });
      item.removed = true;
    } catch (error) {
      item.error = error.message;
    }
  }
  return [...plan, ...customErrors];
}

function git(cwd, args, { input, allowed = [0] } = {}) {
  const result = spawnSync('git', args, {
    cwd, input, encoding: 'utf8', windowsHide: true, maxBuffer: 16 * 1024 * 1024,
    env: { ...process.env, GIT_OPTIONAL_LOCKS: '0', GIT_TERMINAL_PROMPT: '0' },
  });
  if (!allowed.includes(result.status)) throw new Error(result.error?.message || result.stderr?.trim() || `git ${args[0]} failed`);
  return result;
}

export function inspectWorkspace(root, options = {}) {
  root = fs.realpathSync.native(root);
  const entries = parseWorktrees(git(root, ['worktree', 'list', '--porcelain', '-z']).stdout);
  const selected = options.current
    ? entries.filter(entry => sameLocation(entry.path, root))
    : entries;
  if (!selected.length) throw new Error('Run --current from the selected worktree root');
  const mainExists = git(root, ['show-ref', '--verify', '--quiet', 'refs/heads/main'], { allowed: [0, 1] }).status === 0;
  const worktrees = selected.map(entry => {
    const isPrimary = entry === entries[0];
    if (entry.prunable || !fs.existsSync(entry.path)) {
      return { ...entry, isPrimary, clean: false, error: 'Missing or prunable worktree; inspect before removal' };
    }
    const status = git(entry.path, ['status', '--porcelain=v1', '-uall']).stdout;
    const dirtyPaths = status.split(/\r?\n/).filter(Boolean);
    const committed = git(entry.path, ['log', '-1', '--format=%cI']).stdout.trim();
    const merged = mainExists && git(root, ['merge-base', '--is-ancestor', entry.head, 'refs/heads/main'], { allowed: [0, 1] }).status === 0;
    const clean = dirtyPaths.length === 0;
    const worktree = { ...entry, isPrimary, clean, merged, committed, dirtyPaths };
    try {
      worktree.artifacts = cleanWorktreeArtifacts(worktree, options);
    } catch (error) {
      worktree.error = error.message;
    }
    worktree.retirementReview = !isPrimary && !entry.locked && clean && merged;
    return worktree;
  });
  const checkedOut = new Set(entries.map(entry => entry.branch).filter(Boolean));
  const mergedBranches = (options.current || !mainExists ? '' : git(root, ['branch', '--merged', 'main', '--format=%(refname:short)']).stdout)
    .split(/\r?\n/).filter(Boolean)
    .filter(branch => branch !== 'main' && !checkedOut.has(`refs/heads/${branch}`));
  return {
    mode: options.apply ? 'apply' : 'plan',
    scope: options.current ? 'current' : 'linked',
    olderThanDays: options.olderThanDays ?? 1,
    worktrees,
    mergedBranchesNotCheckedOut: mergedBranches,
    note: 'Worktree and branch deletion is never automatic. Review ignored files, evidence and preserved commits first.',
  };
}

export function main(args, root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')) {
  let options;
  try { options = parseArgs(args); } catch (error) {
    console.error(`${error.message}\nUsage: node scripts/workspace-hygiene.mjs [--current] [--apply] [--older-than-days 1] [--include-test-output]`);
    return 2;
  }
  try {
    const result = inspectWorkspace(options.current ? process.cwd() : root, options);
    console.log(JSON.stringify(result, null, 2));
    return result.worktrees.some(tree => tree.error || tree.artifacts?.some(item => item.error)) ? 1 : 0;
  } catch (error) {
    console.error(error.message);
    return 1;
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  process.exitCode = main(process.argv.slice(2));
}
