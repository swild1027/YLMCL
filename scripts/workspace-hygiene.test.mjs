import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import {
  cleanWorktreeArtifacts,
  parseArgs,
  parseWorktrees,
} from './workspace-hygiene.mjs';

function repo(root) {
  fs.mkdirSync(root, { recursive: true });
  const git = (...args) => execFileSync('git', args, { cwd: root, windowsHide: true, stdio: 'pipe' });
  git('init', '-b', 'main');
  fs.writeFileSync(path.join(root, '.gitignore'), '/target/\n/frontend/\n/.serena/cache/\n');
  return git;
}

test('parses linked, detached and prunable worktrees', () => {
  const entries = parseWorktrees([
    'worktree C:/repo with spaces',
    'HEAD 1111111111111111111111111111111111111111',
    'branch refs/heads/main',
    '',
    'worktree C:/repo/workspaces/old',
    'HEAD 2222222222222222222222222222222222222222',
    'detached',
    'prunable gitdir file points to non-existent location',
    '',
  ].join('\n'));
  assert.equal(entries.length, 2);
  assert.equal(entries[0].path, 'C:/repo with spaces');
  assert.equal(entries[0].branch, 'refs/heads/main');
  assert.equal(entries[1].detached, true);
  assert.equal(entries[1].prunable, true);
  assert.throws(() => parseWorktrees('worktree C:/incomplete'), /Invalid/);
});

test('arguments are explicit and bounded', () => {
  assert.deepEqual(parseArgs([]), { apply: false, olderThanDays: 1 });
  assert.deepEqual(parseArgs(['--apply', '--older-than-days', '2']), { apply: true, olderThanDays: 2 });
  assert.throws(() => parseArgs(['--older-than-days', '-1']), /non-negative/);
  assert.throws(() => parseArgs(['--older-than-days', '']), /non-negative/);
  assert.throws(() => parseArgs(['--force']), /Unknown argument/);
});

test('apply removes only expired artifacts from clean linked trees', t => {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), 'ylmcl-workspace-hygiene-'));
  t.after(() => fs.rmSync(home, { recursive: true, force: true }));
  const linked = path.join(home, 'linked');
  const dirty = path.join(home, 'dirty');
  for (const root of [linked, dirty]) {
    repo(root);
    fs.mkdirSync(path.join(root, 'target/debug'), { recursive: true });
    fs.writeFileSync(path.join(root, 'target/debug/build.bin'), 'rebuildable');
    fs.mkdirSync(path.join(root, 'target/custom-tauri'), { recursive: true });
    fs.writeFileSync(path.join(root, 'target/custom-tauri/CACHEDIR.TAG'), 'cargo cache');
    fs.writeFileSync(path.join(root, 'target/custom-tauri/.rustc_info.json'), '{}');
    fs.mkdirSync(path.join(root, 'target/custom-tauri/debug'), { recursive: true });
    fs.writeFileSync(path.join(root, 'target/custom-tauri/debug/build.bin'), 'rebuildable');
    fs.writeFileSync(path.join(root, 'target/custom-tauri/evidence.json'), 'keep evidence');
    fs.mkdirSync(path.join(root, 'frontend/src-tauri/target/debug'), { recursive: true });
    fs.writeFileSync(path.join(root, 'frontend/src-tauri/target/evidence.json'), 'keep native evidence');
    fs.mkdirSync(path.join(root, 'target/test-tmp'), { recursive: true });
    fs.writeFileSync(path.join(root, 'target/test-tmp/world.dat'), 'keep');
  }
  const clock = { now: Date.now() + 2 * 86_400_000 };
  const plan = cleanWorktreeArtifacts({ path: linked, clean: true, isPrimary: false, merged: true }, clock);
  assert.equal(plan[0].eligible, true);
  assert.ok(plan.some(item => item.path === 'target/custom-tauri/debug' && item.eligible));
  assert.equal(fs.existsSync(path.join(linked, 'target/debug/build.bin')), true);

  cleanWorktreeArtifacts({ path: linked, clean: true, isPrimary: false, merged: true }, { apply: true, ...clock });
  assert.equal(fs.existsSync(path.join(linked, 'target/debug')), false);
  assert.equal(fs.existsSync(path.join(linked, 'target/custom-tauri/debug')), false);
  assert.equal(fs.readFileSync(path.join(linked, 'target/custom-tauri/evidence.json'), 'utf8'), 'keep evidence');
  assert.equal(fs.existsSync(path.join(linked, 'frontend/src-tauri/target/debug')), false);
  assert.equal(fs.readFileSync(path.join(linked, 'frontend/src-tauri/target/evidence.json'), 'utf8'), 'keep native evidence');
  assert.equal(fs.readFileSync(path.join(linked, 'target/test-tmp/world.dat'), 'utf8'), 'keep');

  cleanWorktreeArtifacts({ path: dirty, clean: false, isPrimary: false, merged: true }, { apply: true, ...clock });
  assert.equal(fs.existsSync(path.join(dirty, 'target/debug/build.bin')), true);

  fs.mkdirSync(path.join(linked, 'target/debug'), { recursive: true });
  cleanWorktreeArtifacts({ path: linked, clean: true, isPrimary: true, merged: true }, { apply: true, ...clock });
  assert.equal(fs.existsSync(path.join(linked, 'target/debug')), true);
});

test('apply refuses a build-directory junction into another tree', t => {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), 'ylmcl-workspace-link-'));
  t.after(() => fs.rmSync(home, { recursive: true, force: true }));
  const root = path.join(home, 'worktree'), outside = path.join(home, 'preserved');
  repo(root);
  fs.mkdirSync(path.join(root, 'target'), { recursive: true });
  fs.mkdirSync(outside);
  fs.writeFileSync(path.join(outside, 'evidence.txt'), 'retain');
  fs.symlinkSync(outside, path.join(root, 'target/debug'), process.platform === 'win32' ? 'junction' : 'dir');
  const result = cleanWorktreeArtifacts({ path: root, clean: true, isPrimary: false, merged: true }, { apply: true, olderThanDays: 0, now: Date.now() + 10000 });
  assert.equal(result.find(item => item.path === 'target/debug').eligible, false);
  assert.equal(fs.readFileSync(path.join(outside, 'evidence.txt'), 'utf8'), 'retain');
});

test('explicit current cleanup protects tracked, fresh and nested repository files', t => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'ylmcl-workspace-owned-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const git = repo(root);
  const create = (relative, data = 'fixture') => {
    fs.mkdirSync(path.dirname(path.join(root, relative)), { recursive: true });
    fs.writeFileSync(path.join(root, relative), data);
  };
  create('target/debug/tracked.bin');
  git('add', '-f', 'target/debug/tracked.bin');
  create('target/release/fresh.bin');
  const old = new Date(Date.now() - 3 * 86_400_000);
  fs.utimesSync(path.join(root, 'target/release'), old, old);
  create('frontend/dist/.git', 'gitdir: ../elsewhere');
  create('target/test-tmp/case/world.dat');
  create('frontend/src-tauri/gen/schemas/file.json');
  create('frontend/src-tauri/gen/handwritten.txt');
  const worktree = { path: root, clean: false, isPrimary: true };
  const byPath = Object.fromEntries(cleanWorktreeArtifacts(worktree, { apply: true, current: true })
    .map(item => [item.path, item]));
  assert.match(byPath['target/debug'].reason, /tracked/);
  assert.match(byPath['target/release'].reason, /Newer/);
  assert.match(byPath['frontend/dist'].reason, /nested Git/);
  assert.ok(fs.existsSync(path.join(root, 'target/test-tmp/case/world.dat')));
  cleanWorktreeArtifacts(worktree, { apply: true, current: true, olderThanDays: 0, testOutput: true });
  assert.ok(!fs.existsSync(path.join(root, 'target/test-tmp')));
  assert.ok(!fs.existsSync(path.join(root, 'frontend/src-tauri/gen/schemas')));
  assert.ok(fs.existsSync(path.join(root, 'frontend/src-tauri/gen/handwritten.txt')));
  assert.ok(fs.existsSync(path.join(root, 'target/debug/tracked.bin')));
});

test('pnpm links are removed without recursively following their targets', t => {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), 'ylmcl-workspace-pnpm-'));
  t.after(() => fs.rmSync(home, { recursive: true, force: true }));
  const root = path.join(home, 'repository'), outside = path.join(home, 'preserved');
  repo(root);
  fs.mkdirSync(outside);
  fs.writeFileSync(path.join(outside, 'keep.txt'), 'preserved');
  fs.mkdirSync(path.join(root, 'frontend/node_modules'), { recursive: true });
  fs.symlinkSync(outside, path.join(root, 'frontend/node_modules/link'), process.platform === 'win32' ? 'junction' : 'dir');
  const result = cleanWorktreeArtifacts({ path: root }, { apply: true, current: true, olderThanDays: 0 });
  assert.equal(result.find(item => item.path === 'frontend/node_modules').removed, true);
  assert.equal(fs.readFileSync(path.join(outside, 'keep.txt'), 'utf8'), 'preserved');
});
