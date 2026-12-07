#!/usr/bin/env node
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawnSync } from 'node:child_process';
import { parseWorktrees } from './workspace-hygiene.mjs';

function git(cwd, args) {
  const result = spawnSync('git', args, {
    cwd, encoding: 'utf8', windowsHide: true, maxBuffer: 4 * 1024 * 1024,
    env: { ...process.env, GIT_OPTIONAL_LOCKS: '0', GIT_TERMINAL_PROMPT: '0' },
  });
  if (result.status !== 0) throw new Error(result.stderr?.trim() || 'Git inspection failed');
  // The first two columns of status --short distinguish index and worktree changes.
  return result.stdout.replace(/\r?\n$/, '');
}

export function brief(cwd = process.cwd(), { includeHandoff = false } = {}) {
  const current = git(cwd, ['rev-parse', '--show-toplevel']);
  const [primary] = parseWorktrees(git(current, ['worktree', 'list', '--porcelain']));
  if (!primary) throw new Error('No primary worktree');
  const handoff = path.join(primary.path, 'agents', 'CURRENT.md');
  if (!fs.existsSync(handoff)) throw new Error('Primary handoff missing: ' + handoff);
  return {
    primary: primary.path,
    primary_head: primary.head,
    workspace: current,
    head: git(current, ['rev-parse', 'HEAD']),
    branch: git(current, ['rev-parse', '--abbrev-ref', 'HEAD']),
    dirty: git(current, ['status', '--short']),
    handoff_file: handoff,
    ...(includeHandoff ? { handoff: fs.readFileSync(handoff, 'utf8') } : {}),
  };
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    const args = process.argv.slice(2);
    if (args.length === 1 && args[0] === '--help') {
      console.log('Usage: node scripts/brief.mjs [--handoff]');
    } else {
      if (args.length && (args.length !== 1 || args[0] !== '--handoff')) throw new Error('Use --help to list supported options');
      console.log(JSON.stringify(brief(process.cwd(), { includeHandoff: args.length === 1 }), null, 2));
    }
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
