#!/usr/bin/env node
// Audit retired worktrees and remove only expired, reproducible artifacts on explicit request.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawnSync } from 'node:child_process';

export const artifactPaths = Object.freeze([
  'target/debug',
  'target/release',
  'frontend/node_modules',
  'frontend/dist',
  'frontend/src-tauri/target/debug',
  'frontend/src-tauri/target/release',
]);

function customCargoArtifacts(root) {
  const target = path.join(root, 'target');
  if (!fs.existsSync(target)) return [];
  return fs.readdirSync(target, { withFileTypes: true })
    .filter(entry => entry.isDirectory()
      && fs.existsSync(path.join(target, entry.name, 'CACHEDIR.TAG'))
      && fs.existsSync(path.join(target, entry.name, '.rustc_info.json')))
    .flatMap(entry => ['debug', 'release'].map(profile => `target/${entry.name}/${profile}`))
    .sort();
}

export function parseWorktrees(text) {
  const entries = [];
  for (const block of text.trim().split(/\n\n/)) {
    if (!block.trim()) continue;
    const lines = block.split(/\r?\n/);
    const location = lines.find(line => line.startsWith('worktree '))?.slice(9);
    const head = lines.find(line => line.startsWith('HEAD '))?.slice(5);
    if (!location || !head) throw new Error('Invalid git worktree record');
    entries.push({
      path: location,
      head,
      branch: lines.find(line => line.startsWith('branch '))?.slice(7) ?? null,
      detached: lines.includes('detached'),
      prunable: lines.some(line => line.startsWith('prunable')),
    });
  }
  return entries;
}

export function parseArgs(args) {
  const options = { apply: false, olderThanDays: 1 };
  for (let index = 0; index < args.length; index++) {
    if (args[index] === '--apply') options.apply = true;
    else if (args[index] === '--older-than-days' && index + 1 < args.length) {
      options.olderThanDays = Number(args[++index]);
      if (!Number.isFinite(options.olderThanDays) || options.olderThanDays < 0) {
        throw new Error('--older-than-days requires a non-negative number');
      }
    } else throw new Error(`Unknown argument: ${args[index]}`);
  }
  return options;
}

export function cleanWorktreeArtifacts(worktree, options = {}) {
  const apply = options.apply ?? false;
  const olderThanDays = options.olderThanDays ?? 1;
  const now = options.now ?? Date.now();
  const cutoff = now - olderThanDays * 24 * 60 * 60 * 1000;
  const artifacts = [];
  const candidates = new Set([...artifactPaths, ...customCargoArtifacts(worktree.path)]);
  for (const relative of candidates) {
    const location = path.resolve(worktree.path, relative);
    const relation = path.relative(worktree.path, location);
    if (relation.startsWith('..') || path.isAbsolute(relation)) throw new Error(`Outside worktree: ${relative}`);
    if (!fs.existsSync(location)) continue;
    const stat = fs.lstatSync(location);
    const resolvedRelation = path.relative(fs.realpathSync(worktree.path), fs.realpathSync(location));
    const safe = stat.isDirectory() && !stat.isSymbolicLink()
      && !resolvedRelation.startsWith('..') && !path.isAbsolute(resolvedRelation);
    const eligible = safe && !worktree.isPrimary && worktree.clean && !worktree.prunable && stat.mtimeMs <= cutoff;
    const item = { path: relative, mtime: stat.mtime.toISOString(), eligible, removed: false,
      ...(!safe ? { reason: 'Not an owned regular build directory; refusing symlink or outside target' } : {}) };
    if (apply && eligible) {
      fs.rmSync(location, { recursive: true, force: true, maxRetries: 3, retryDelay: 100 });
      item.removed = !fs.existsSync(location);
      if (!item.removed) throw new Error(`Artifact still exists: ${location}`);
    }
    artifacts.push(item);
  }
  return artifacts;
}

function git(cwd, args, allowFailure = false) {
  const result = spawnSync('git', args, {
    cwd, encoding: 'utf8', windowsHide: true, maxBuffer: 16 * 1024 * 1024,
    env: { ...process.env, GIT_OPTIONAL_LOCKS: '0', GIT_TERMINAL_PROMPT: '0' },
  });
  if (!allowFailure && result.status !== 0) throw new Error(result.stderr.trim() || `git ${args[0]} failed`);
  return result;
}

export function inspectWorkspace(root, options = {}) {
  root = path.resolve(root);
  const entries = parseWorktrees(git(root, ['worktree', 'list', '--porcelain']).stdout);
  const worktrees = entries.map((entry, index) => {
    const isPrimary = index === 0;
    if (entry.prunable || !fs.existsSync(entry.path)) {
      return { ...entry, isPrimary, clean: false, error: 'Missing or prunable worktree; inspect before removal' };
    }
    const status = git(entry.path, ['status', '--porcelain=v1', '-uall']).stdout;
    const dirtyPaths = status.split(/\r?\n/).filter(Boolean);
    const committed = git(entry.path, ['log', '-1', '--format=%cI']).stdout.trim();
    const merged = git(root, ['merge-base', '--is-ancestor', entry.head, 'main'], true).status === 0;
    const clean = dirtyPaths.length === 0;
    const worktree = { ...entry, isPrimary, clean, merged, committed, dirtyPaths };
    try {
      worktree.artifacts = cleanWorktreeArtifacts(worktree, options);
    } catch (error) {
      worktree.error = error.message;
    }
    worktree.retirementReview = !isPrimary && clean && merged;
    return worktree;
  });
  const checkedOut = new Set(entries.map(entry => entry.branch).filter(Boolean));
  const mergedBranches = git(root, ['branch', '--merged', 'main', '--format=%(refname:short)']).stdout
    .split(/\r?\n/).filter(Boolean)
    .filter(branch => branch !== 'main' && !checkedOut.has(`refs/heads/${branch}`));
  return {
    mode: options.apply ? 'apply' : 'plan',
    olderThanDays: options.olderThanDays ?? 1,
    worktrees,
    mergedBranchesNotCheckedOut: mergedBranches,
    note: 'Worktree and branch deletion is never automatic. Review ignored files, evidence and preserved commits first.',
  };
}

export function main(args, root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')) {
  let options;
  try { options = parseArgs(args); } catch (error) {
    console.error(`${error.message}\nUsage: node scripts/workspace-hygiene.mjs [--apply] [--older-than-days 1]`);
    return 2;
  }
  try {
    console.log(JSON.stringify(inspectWorkspace(root, options), null, 2));
    return 0;
  } catch (error) {
    console.error(error.message);
    return 1;
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  process.exitCode = main(process.argv.slice(2));
}
