import assert from 'node:assert/strict';
import { test } from 'node:test';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { inspectPaths } from './git-doctor.mjs';

test('allows source, fixtures, lockfiles and environment example', () => {
  assert.deepEqual(inspectPaths(['crates/ylmcl-app/src/accounts.rs', 'Cargo.lock',
    'frontend/src-tauri/Cargo.lock', 'frontend/pnpm-lock.yaml', 'fixtures/client.json', '.env.example']), []);
});

test('blocks generated/private paths and Windows case collisions', () => {
  assert.equal(inspectPaths(['frontend/node_modules/a', 'target/a', '.env.local',
    'data-rust/accounts.json', 'agents/.coord.lock', 'src/A.rs', 'src/a.rs']).length, 6);
});

test('diagnostics preserve refs, index, config and working tree; staged guard rejects private files', () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'ylmcl-git-doctor-'));
  const git = (...args) => {
    const result = spawnSync('git', args, { cwd: root, encoding: 'utf8', windowsHide: true });
    assert.equal(result.status, 0, result.stderr);
    return result.stdout;
  };
  try {
    git('init', '--quiet');
    git('config', 'user.name', 'Doctor test');
    git('config', 'user.email', 'test@example.invalid');
    git('config', 'commit.gpgsign', 'false');
    git('config', 'core.hooksPath', path.join(root, '.git', 'hooks'));
    fs.writeFileSync(path.join(root, 'source.txt'), 'source\n');
    git('add', 'source.txt');
    git('commit', '--quiet', '-m', 'test baseline');
    const script = fileURLToPath(new URL('./git-doctor.mjs', import.meta.url));
    const run = () => spawnSync(process.execPath, [script, '--check', '--staged', '--integrity'], {
      cwd: root, encoding: 'utf8', windowsHide: true,
    });
    const before = ['HEAD', 'index', 'config'].map(f => fs.readFileSync(path.join(root, '.git', f)));
    const refs = git('show-ref');
    const good = run();
    assert.equal(good.status, 0, good.stderr);
    assert.equal(git('show-ref'), refs);
    assert.equal(git('status', '--porcelain'), '');
    for (const [i, f] of ['HEAD', 'index', 'config'].entries()) {
      assert.deepEqual(fs.readFileSync(path.join(root, '.git', f)), before[i]);
    }
    fs.writeFileSync(path.join(root, '.env'), 'SAMPLE=value\n');
    git('add', '.env');
    const bad = run();
    assert.equal(bad.status, 1);
    assert.match(bad.stderr, /Generated\/private path in index: \.env/);
    assert.match(git('status', '--porcelain'), /A  \.env/);
    fs.mkdirSync(path.join(root, 'scripts', 'git-hooks'), { recursive: true });
    fs.copyFileSync(new URL('./git-doctor.mjs', import.meta.url), path.join(root, 'scripts', 'git-doctor.mjs'));
    const hook = path.join(root, 'scripts', 'git-hooks', 'pre-commit');
    fs.copyFileSync(new URL('./git-hooks/pre-commit', import.meta.url), hook);
    fs.chmodSync(hook, 0o755);
    git('config', 'core.hooksPath', 'scripts/git-hooks');
    const beforeCommit = git('rev-parse', 'HEAD');
    const rejected = spawnSync('git', ['commit', '-m', 'must reject private file'], {
      cwd: root, encoding: 'utf8', windowsHide: true,
    });
    assert.equal(rejected.status, 1, rejected.stderr);
    assert.match(rejected.stderr, /Generated\/private path in index: \.env/);
    assert.equal(git('rev-parse', 'HEAD'), beforeCommit);
    assert.match(git('status', '--porcelain'), /A  \.env/);
    git('restore', '--staged', '--', '.env');
    const sensitiveLine = 'TEST_SECRET_SHOULD_NOT_BE_PRINTED';
    fs.writeFileSync(path.join(root, 'source.txt'), `${sensitiveLine}  \n`);
    git('add', 'source.txt');
    const stagedIndex = fs.readFileSync(path.join(root, '.git', 'index'));
    const whitespace = run();
    assert.equal(whitespace.status, 1);
    assert.match(whitespace.stderr, /whitespace\/conflict markers/);
    assert.ok(!`${whitespace.stdout}${whitespace.stderr}`.includes(sensitiveLine));
    assert.deepEqual(fs.readFileSync(path.join(root, '.git', 'index')), stagedIndex);
  } finally {
    // Only the temp directory allocated by this test is removed.
    assert.equal(path.dirname(path.resolve(root)), path.resolve(os.tmpdir()));
    assert.ok(path.basename(root).startsWith('ylmcl-git-doctor-'));
    fs.rmSync(root, { recursive: true, force: true });
  }
});
