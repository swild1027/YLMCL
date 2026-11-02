#!/usr/bin/env node
// Read-only diagnostics. Never stages, fetches, fixes, deletes, or changes config.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawnSync } from 'node:child_process';

export function inspectPaths(paths) {
  const issues = [];
  const seen = new Map();
  for (const name of paths) {
    const folded = name.toLowerCase();
    if (seen.has(folded) && seen.get(folded) !== name) {
      issues.push(`Windows case collision: ${seen.get(folded)} / ${name}`);
    }
    seen.set(folded, name);
    // Match known generated/private locations, not source files named accounts.
    if (/(^|\/)(target|node_modules|dist|\.native-webview|\.native-release-webview)(\/|$)/i.test(name)
      || /^(data-rust|webview|\.taste-skill)\//i.test(name)
      || /(^|\/)\.env(?:\..*)?$/i.test(name) && !/(^|\/)\.env\.example$/i.test(name)
      || /^agents\/(\.coord\.lock|\.coord-record\.json(?:\..*\.tmp)?)$/.test(name)
      || /^agents\/[^/]+\/CURRENT\.json\..*\.tmp$/.test(name)) {
      issues.push(`Generated/private path in index: ${name}`);
    }
  }
  return issues;
}

export function doctor(args = [], cwd = process.cwd()) {
  const allowed = new Set(['--check', '--staged', '--integrity', '--require-bash']);
  if (args.some(arg => !allowed.has(arg))) {
    console.error('Usage: node scripts/git-doctor.mjs [--check] [--staged] [--integrity] [--require-bash]');
    return 2;
  }
  let failures = 0;
  const fail = message => { console.error(`FAIL ${message}`); failures++; };
  const run = values => spawnSync('git', values, {
    cwd, encoding: 'utf8', windowsHide: true, maxBuffer: 16 * 1024 * 1024,
    env: { ...process.env, GIT_OPTIONAL_LOCKS: '0', GIT_TERMINAL_PROMPT: '0' },
  });
  const root = run(['rev-parse', '--show-toplevel']);
  if (root.status !== 0) {
    console.error('FAIL Git unavailable or current directory is not a working tree');
    return 1;
  }
  cwd = root.stdout.trim();
  const version = run(['--version']);
  console.log(version.stdout.trim());
  const branch = run(['symbolic-ref', '--quiet', '--short', 'HEAD']);
  console.log(`Branch: ${branch.status === 0 ? branch.stdout.trim() : '(detached HEAD)'}`);
  const upstream = run(['rev-parse', '--abbrev-ref', '--symbolic-full-name', '@{upstream}']);
  if (upstream.status === 0) {
    const counts = run(['rev-list', '--left-right', '--count', 'HEAD...@{upstream}']);
    if (counts.status === 0) {
      const [ahead, behind] = counts.stdout.trim().split(/\s+/);
      console.log(`Upstream: ${upstream.stdout.trim()}; ahead=${ahead}, behind=${behind} (local refs; no fetch)`);
    } else fail('Cannot compare upstream history');
  } else console.log('WARN No upstream (normal for a new local branch)');
  const files = run(['ls-files', '--cached', '-z']);
  if (files.status !== 0) fail('Cannot read index');
  else {
    const names = files.stdout.split('\0').filter(Boolean);
    for (const issue of inspectPaths(names)) fail(issue);
    console.log(`Index paths checked: ${names.length}`);
  }
  const conflicts = run(['ls-files', '--unmerged', '-z']);
  if (conflicts.status !== 0 || conflicts.stdout) fail('Index has unresolved conflicts or could not be read');
  for (const params of args.includes('--staged') ? [['diff', '--cached', '--check']] : [
    ['diff', '--check'], ['diff', '--cached', '--check'],
  ]) {
    const result = run(params);
    if (result.status !== 0) {
      fail(`${params.join(' ')}: whitespace/conflict markers or Git error`);
      // Do not echo diff diagnostics: they can include secret-bearing lines.
      console.error('Inspect the indicated diff locally; contents are not echoed by this tool.');
    }
  }
  if (args.includes('--integrity')) {
    const result = run(['fsck', '--connectivity-only', '--no-dangling']);
    if (result.status !== 0) fail('Git object connectivity check failed');
    else console.log('Object connectivity: OK (no garbage collection)');
  }
  if (process.platform === 'win32' || args.includes('--require-bash')) {
    const candidates = [process.env.KIMI_SHELL_PATH,
      process.env.ProgramFiles && path.join(process.env.ProgramFiles, 'Git/bin/bash.exe'),
      process.env.LOCALAPPDATA && path.join(process.env.LOCALAPPDATA, 'Programs/Git/bin/bash.exe'),
      process.env.LOCALAPPDATA && path.join(process.env.LOCALAPPDATA, 'Programs/YLMCL-DevTools/PortableGit/bin/bash.exe'),
    ].filter(Boolean);
    const bash = candidates.find(candidate => fs.existsSync(candidate));
    if (!bash) {
      const message = 'Git Bash not found in KIMI_SHELL_PATH/common install paths; see docs/GIT-WORKFLOW.md';
      if (args.includes('--require-bash')) fail(message);
      else console.log(`WARN ${message} (does not prevent repository Git commands)`);
    } else {
      const result = spawnSync(bash, ['--noprofile', '--norc', '-c', 'printf bash-ready'], {
        cwd, encoding: 'utf8', windowsHide: true, timeout: 10000,
      });
      if (result.status !== 0 || result.stdout !== 'bash-ready') {
        if (args.includes('--require-bash')) fail('Git Bash smoke check failed');
        else console.log('WARN Git Bash found but smoke check failed');
      } else console.log('Git Bash: OK');
    }
  }
  console.log(`Git checks: ${failures} failure(s). No files/config/refs changed.`);
  return failures ? 1 : 0;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  process.exitCode = doctor(process.argv.slice(2));
}
