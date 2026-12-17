import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { checksFor } from './check.mjs';

test('all checks cover the root and GPUI baseline, not the retired Tauri shell', () => {
  const tasks = checksFor('all');
  const rustTests = tasks.filter(t => t.command === 'cargo' && ['nextest', 'test'].includes(t.args[0]));
  assert.equal(rustTests.length, 3);
  const matching = rustTests.filter(t => t.args.includes('--workspace'));
  assert.equal(matching.length, 2);
  assert.ok(matching.some(t => t.args[0] === 'nextest' && t.args[1] === 'run'
    && t.args.includes('.config/nextest.toml') && !t.args.includes('--lib') && !t.args.includes('--doc')));
  assert.ok(matching.some(t => t.args[0] === 'test' && t.args.includes('--doc')));
  assert.ok(rustTests.some(t => t.args.includes('desktop-gpui/Cargo.toml') && t.args.includes('ui-replay')));
  assert.ok(!tasks.some(t => t.cwd === 'frontend' || t.args.includes('frontend/src-tauri/Cargo.toml')));
  assert.ok(tasks.some(t => t.args.includes('scripts/git-doctor.mjs')));
  if (process.platform === 'win32') {
    assert.ok(tasks.some(t => ['pwsh', 'powershell'].includes(t.command) && t.args.includes('scripts/stage-native.test.ps1')));
  }
  for (const task of tasks.filter(t => t.command === 'cargo' && !t.args.includes('fmt'))) {
    assert.ok(task.args.includes('--locked'));
  }
});

test('scopes are explicit and cannot accept arbitrary commands', () => {
  assert.throws(() => checksFor('all; echo injected'), /Unknown scope/);
  assert.throws(() => checksFor('__proto__'), /Unknown scope/);
  const restore = t => t.command === 'node' && t.args[0] === 'scripts/prepare-test-fixtures.mjs';
  assert.equal(checksFor('rust').filter(restore).length, 1);
  assert.ok(checksFor('rust').every(t => t.command === 'cargo' || restore(t)));
  assert.ok(!checksFor('rust', 'ylmcl-storage').some(restore));
  for (const retired of ['browser','frontend','native']) assert.throws(() => checksFor(retired), /Unknown scope/);
});

test('plan mode does not run builds; malformed arguments fail', () => {
  const script = fileURLToPath(new URL('./check.mjs', import.meta.url));
  const plan = spawnSync(process.execPath, [script, '--scope', 'all', '--plan'], { encoding: 'utf8' });
  assert.equal(plan.status, 0, plan.stderr);
  assert.match(plan.stdout, /desktop-gpui\/Cargo.toml --features ui-replay/);
  assert.doesNotMatch(plan.stdout, /build:native|src-tauri/);
  const bad = spawnSync(process.execPath, [script, '--scope', 'rust', '--unexpected'], { encoding: 'utf8' });
  assert.equal(bad.status, 2);
  const duplicate = spawnSync(process.execPath, [script, '--scope', 'rust', '--scope', 'native', '--plan'], { encoding: 'utf8' });
  assert.equal(duplicate.status, 2);
});

test('a package check narrows every Rust command and preserves the workspace checks', () => {
  const script = fileURLToPath(new URL('./check.mjs', import.meta.url));
  const plan = spawnSync(process.execPath, [script, '--scope', 'rust', '--package', 'ylmcl-core', '--plan'], { encoding: 'utf8' });
  assert.equal(plan.status, 0, plan.stderr);
  assert.deepEqual(plan.stdout.trim().split(/\r?\n/), [
    '[.] cargo fmt -p ylmcl-core --check',
    '[.] node scripts/prepare-test-fixtures.mjs',
    '[.] cargo nextest run --config-file .config/nextest.toml -p ylmcl-core --locked',
    '[.] cargo test -p ylmcl-core --locked --doc -- --test-threads=1',
    '[.] cargo clippy -p ylmcl-core --all-targets --locked -- -D warnings',
  ]);
  assert.throws(() => checksFor('all', 'ylmcl-core'), /--scope rust/);
  assert.throws(() => checksFor('rust', '--workspace'), /package name/);
});

test('launch compatibility is runnable alone and the full check cannot omit its real JVM witness', () => {
  const launch = checksFor('launch');
  const witness = task => task.command === 'node' && task.args.includes('scripts/check-launch-jvm.mjs');
  assert.ok(launch.some(witness));
  assert.ok(checksFor('all').some(witness));
  assert.ok(launch.some(task => task.command === 'cargo' && task.args.includes('launch_plan') && task.args.includes('install_plan_parity')));
});

test('architecture check gates direct Cargo edges and infallible business logging', () => {
  const gate = checksFor('architecture');
  assert.ok(gate.some(t => t.args.includes('scripts/check-architecture.mjs')));
  const lint = gate.find(t => t.command === 'cargo' && t.args[0] === 'clippy');
  for (const value of ['--locked', '--lib', 'ylmcl-app', 'ylmcl-download',
    'ylmcl-orchestrator', 'ylmcl-storage', 'clippy::print_stdout', 'clippy::print_stderr']) {
    assert.ok(lint.args.includes(value));
  }
  assert.ok(!lint.args.includes('ylmcl-cli'));
  assert.ok(checksFor('all').some(t => t.args.includes('scripts/check-architecture.mjs')));
});
