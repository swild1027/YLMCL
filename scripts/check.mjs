#!/usr/bin/env node
// Explicit scopes, shared by developers and CI. No automatic staging or fixes.
import { spawnSync } from 'node:child_process';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

export function checksFor(scope) {
  const task = (command, args, cwd = '.') => ({ command, args, cwd });
  const windowsShell = process.platform === 'win32' && spawnSync('where.exe', ['pwsh.exe'], { windowsHide: true, stdio: 'ignore' }).status === 0 ? 'pwsh' : 'powershell';
  const repository = [
    task('node', ['scripts/git-doctor.mjs', '--check']),
    task('node', ['scripts/check-context.mjs']),
    task('node', ['--test', 'scripts/git-doctor.test.mjs', 'scripts/check.test.mjs', 'scripts/workspace-hygiene.test.mjs', 'scripts/check-context.test.mjs', 'scripts/brief.test.mjs']),
    ...(process.platform === 'win32'
      ? [task(windowsShell, ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', 'scripts/stage-native.test.ps1'])] : []),
  ];
  const rust = [
    task('cargo', ['fmt', '--all', '--check']),
    task('cargo', ['test', '--workspace', '--locked', '--', '--test-threads=1']),
    task('cargo', ['clippy', '--workspace', '--all-targets', '--locked', '--', '-D', 'warnings']),
  ];
  const frontend = [task('pnpm', ['test'], 'frontend'), task('pnpm', ['build'], 'frontend')];
  const native = [
    task('cargo', ['fmt', '--manifest-path', 'frontend/src-tauri/Cargo.toml', '--check']),
    task('pnpm', ['build:native'], 'frontend'),
    task('cargo', ['test', '--manifest-path', 'frontend/src-tauri/Cargo.toml', '--locked', '--', '--test-threads=1']),
  ];
  const browser = [task('node', ['tests/browser.mjs'], 'frontend')];
  const groups = { repository, rust, frontend, native, browser, all: [...repository, ...rust, ...frontend, ...native] };
  if (!Object.hasOwn(groups, scope)) throw new Error(`Unknown scope: ${scope}`);
  return groups[scope];
}

export function main(args) {
  if (args.length < 2 || args[0] !== '--scope' || args.length > 3
    || args.length === 3 && args[2] !== '--plan') {
    console.error('Usage: node scripts/check.mjs --scope repository|rust|frontend|native|browser|all [--plan]');
    return 2;
  }
  let tasks;
  try { tasks = checksFor(args[1]); } catch (error) { console.error(error.message); return 2; }
  const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
  for (const task of tasks) {
    console.log(`[${task.cwd}] ${task.command} ${task.args.join(' ')}`);
    if (args.includes('--plan')) continue;
    const result = spawnSync(task.command === 'node' ? process.execPath : task.command, task.args, {
      cwd: path.resolve(root, task.cwd), stdio: 'inherit', windowsHide: true,
      // pnpm.cmd requires cmd.exe. All arguments come from the fixed plan above.
      shell: process.platform === 'win32' && task.command === 'pnpm',
    });
    if (result.error) console.error(result.error.message);
    if (result.status !== 0) return result.status ?? 1;
  }
  return 0;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  process.exitCode = main(process.argv.slice(2));
}
