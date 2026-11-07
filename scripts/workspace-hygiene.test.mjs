import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {
  cleanWorktreeArtifacts,
  parseArgs,
  parseWorktrees,
} from './workspace-hygiene.mjs';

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
  assert.throws(() => parseArgs(['--force']), /Unknown argument/);
});

test('apply removes only expired artifacts from clean linked trees', t => {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), 'ylmcl-workspace-hygiene-'));
  t.after(() => fs.rmSync(home, { recursive: true, force: true }));
  const linked = path.join(home, 'linked');
  const dirty = path.join(home, 'dirty');
  for (const root of [linked, dirty]) {
    fs.mkdirSync(path.join(root, 'target/debug'), { recursive: true });
    fs.writeFileSync(path.join(root, 'target/debug/build.bin'), 'rebuildable');
    fs.mkdirSync(path.join(root, 'target/custom-tauri'), { recursive: true });
    fs.writeFileSync(path.join(root, 'target/custom-tauri/CACHEDIR.TAG'), 'cargo cache');
    fs.writeFileSync(path.join(root, 'target/custom-tauri/.rustc_info.json'), '{}');
    fs.mkdirSync(path.join(root, 'target/test-tmp'), { recursive: true });
    fs.writeFileSync(path.join(root, 'target/test-tmp/world.dat'), 'keep');
  }
  const now = Date.parse('2026-11-07T00:00:00Z');
  const old = new Date(now - 15 * 24 * 60 * 60 * 1000);
  for (const root of [linked, dirty]) {
    fs.utimesSync(path.join(root, 'target/debug'), old, old);
    fs.utimesSync(path.join(root, 'target/custom-tauri'), old, old);
  }

  const plan = cleanWorktreeArtifacts({ path: linked, clean: true, isMain: false }, { now });
  assert.equal(plan[0].eligible, true);
  assert.ok(plan.some(item => item.path === 'target/custom-tauri' && item.eligible));
  assert.equal(fs.existsSync(path.join(linked, 'target/debug/build.bin')), true);

  cleanWorktreeArtifacts({ path: linked, clean: true, isMain: false }, { apply: true, now });
  assert.equal(fs.existsSync(path.join(linked, 'target/debug')), false);
  assert.equal(fs.existsSync(path.join(linked, 'target/custom-tauri')), false);
  assert.equal(fs.readFileSync(path.join(linked, 'target/test-tmp/world.dat'), 'utf8'), 'keep');

  cleanWorktreeArtifacts({ path: dirty, clean: false, isMain: false }, { apply: true, now });
  assert.equal(fs.existsSync(path.join(dirty, 'target/debug/build.bin')), true);

  fs.mkdirSync(path.join(linked, 'target/debug'), { recursive: true });
  fs.utimesSync(path.join(linked, 'target/debug'), old, old);
  cleanWorktreeArtifacts({ path: linked, clean: true, isMain: true }, { apply: true, now });
  assert.equal(fs.existsSync(path.join(linked, 'target/debug')), true);
});
