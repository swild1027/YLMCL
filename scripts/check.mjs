#!/usr/bin/env node
// Explicit scopes, shared by developers and CI. No automatic staging or fixes.
import { spawnSync } from 'node:child_process';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';

export function checksFor(scope, packageName) {
  if (packageName !== undefined && (scope !== 'rust' || !/^[a-zA-Z0-9][a-zA-Z0-9_-]*$/.test(packageName))) {
    throw new Error('--package requires --scope rust and a Cargo package name');
  }
  const task = (command, args, cwd = '.') => ({ command, args, cwd });
  const windowsShell = process.platform === 'win32' && spawnSync('where.exe', ['pwsh.exe'], { windowsHide: true, stdio: 'ignore' }).status === 0 ? 'pwsh' : 'powershell';
  const repository = [
    task('node', ['scripts/git-doctor.mjs', '--check']),
    task('node', ['scripts/check-context.mjs']),
    task('node', ['--test', 'scripts/git-doctor.test.mjs', 'scripts/check.test.mjs', 'scripts/workspace-hygiene.test.mjs', 'scripts/check-context.test.mjs', 'scripts/brief.test.mjs', 'scripts/prepare-test-fixtures.test.mjs', 'scripts/release/versions.test.mjs']),
    ...(process.platform === 'win32'
      ? [task(windowsShell, ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', 'scripts/stage-native.test.ps1'])] : []),
  ];
  const packages = packageName ? ['-p', packageName] : ['--workspace'];
  const rustTests = selectors => [
    task('cargo', ['nextest', 'run', '--config-file', '.config/nextest.toml', ...selectors, '--locked']),
    task('cargo', ['test', ...selectors, '--locked', '--doc', '--', '--test-threads=1']),
  ];
  const nativeManifest = ['--manifest-path', 'frontend/src-tauri/Cargo.toml'];
  const rust = [
    task('cargo', ['fmt', ...(packageName ? packages : ['--all']), '--check']),
    ...(!packageName || packageName === 'ylmcl-core' ? [task('node', ['scripts/prepare-test-fixtures.mjs'])] : []),
    ...rustTests(packages),
    task('cargo', ['clippy', ...packages, '--all-targets', '--locked', '--', '-D', 'warnings']),
  ];
  const frontend = [task('pnpm', ['test'], 'frontend'), task('pnpm', ['build'], 'frontend')];
  const native = [
    task('cargo', ['fmt', ...nativeManifest, '--check']),
    task('pnpm', ['build:native'], 'frontend'),
    ...rustTests(nativeManifest),
  ];
  const browser = [task('node', ['tests/browser.mjs'], 'frontend')];
  const jvm = task('node', ['scripts/check-launch-jvm.mjs']);
  const launch = [task('cargo', ['test', '--locked', '-p', 'ylmcl-core', '--test', 'classpath', '--test', 'launch_plan', '--test', 'install_plan_parity']), jvm];
  const sharedEngine = ['ylmcl-storage', 'ylmcl-download', 'ylmcl-orchestrator', 'ylmcl-app'];
  const architecture = [
    task('node', ['scripts/check-architecture.mjs']),
    task('node', ['--test', 'scripts/check-architecture.test.mjs']),
    task('cargo', ['clippy', ...sharedEngine.flatMap(name => ['-p', name]), '--lib', '--locked',
      '--', '-D', 'clippy::print_stdout', '-D', 'clippy::print_stderr']),
  ];
  const gpui = [task('cargo', ['test', '--locked', '--manifest-path', 'desktop-gpui/Cargo.toml', '--features', 'ui-replay'])];
  // Individual Tauri scopes remain as legacy diagnostics, not the supported baseline.
  const groups = { repository, architecture, rust, launch, gpui, frontend, native, browser, all: [...repository, ...architecture, ...rust, ...gpui, jvm] };
  if (!Object.hasOwn(groups, scope)) throw new Error(`Unknown scope: ${scope}`);
  return groups[scope];
}

export function main(args) {
  let tasks, plan;
  try {
    const { values, tokens } = parseArgs({ args, tokens: true, options: {
      scope: { type: 'string' }, package: { type: 'string' }, plan: { type: 'boolean' },
    } });
    if (tokens.length !== Object.keys(values).length) throw new Error('Specify each option only once');
    tasks = checksFor(values.scope, values.package);
    plan = values.plan;
  } catch (error) {
    console.error(error.message);
    console.error('Usage: node scripts/check.mjs --scope repository|architecture|rust|gpui|launch|all [--package NAME (rust only)] [--plan]');
    return 2;
  }
  const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
  for (const task of tasks) {
    console.log(`[${task.cwd}] ${task.command} ${task.args.join(' ')}`);
    if (plan) continue;
    // The Windows pnpm shim may be a .cmd file. Only fixed pnpm script names
    // from checksFor enter cmd.exe; all other commands receive an argv directly.
    let command = task.command === 'node' ? process.execPath : task.command;
    let commandArgs = task.args;
    if (process.platform === 'win32' && command === 'pnpm') {
      command = 'cmd.exe';
      commandArgs = ['/d', '/c', 'pnpm', ...task.args];
    }
    const result = spawnSync(command, commandArgs, {
      cwd: path.resolve(root, task.cwd), stdio: 'inherit', windowsHide: true,
    });
    if (result.error) console.error(result.error.message);
    if (result.status !== 0) return result.status ?? 1;
  }
  return 0;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  process.exitCode = main(process.argv.slice(2));
}
