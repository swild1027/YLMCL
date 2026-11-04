import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { bootstrapWorktree, isTransferableSource } from './worktree-bootstrap.mjs';
import { Coordinator } from '../agents/coord.mjs';

const roles = ['ds-executor', 'ds-reviewer', 'gpt-executor', 'gpt-reviewer'];

function checkpoint(role) {
  return {
    schema_version: 1,
    role,
    revision: 9,
    updated_at: '2026-11-03T00:00:00.000Z',
    baseline_commit: 'baseline',
    session: null,
    task: {
      id: role + '-task', stage: 'M3', status: 'in_progress', objective: 'test worktree handoff',
      scope: [role + '/'], non_goals: [], completed: [], next_actions: ['continue'],
      blockers: [], dependencies: [],
    },
    read_next: ['docs/M3-M4-PLAN.md'],
    evidence: [],
    working_copy: { attribution: 'fixture owner', paths: [] },
    handoff: { summary: 'fixture state', last_log: 'W-001' },
  };
}

test('real linked worktree receives current context without transferring sessions or ignored files', t => {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), 'ylmcl-worktree-bootstrap-'));
  const source = path.join(home, 'source');
  const target = path.join(home, 'linked');
  fs.mkdirSync(source);
  const git = (cwd, args) => {
    const result = spawnSync('git', args, { cwd, encoding: 'utf8', windowsHide: true });
    assert.equal(result.status, 0, result.stderr);
    return result.stdout;
  };
  t.after(() => {
    if (fs.existsSync(target)) git(source, ['worktree', 'remove', '--force', target]);
    const resolved = fs.realpathSync(home);
    assert.equal(path.dirname(resolved), fs.realpathSync(os.tmpdir()));
    assert.ok(path.basename(resolved).startsWith('ylmcl-worktree-bootstrap-'));
    fs.rmSync(resolved, { recursive: true, force: true });
  });

  git(source, ['init', '--quiet']);
  git(source, ['config', 'user.name', 'Worktree test']);
  git(source, ['config', 'user.email', 'test@example.invalid']);
  git(source, ['config', 'commit.gpgsign', 'false']);
  git(source, ['config', 'core.autocrlf', 'false']);
  git(source, ['config', 'core.hooksPath', path.join(source, '.git', 'hooks')]);
  fs.mkdirSync(path.join(source, 'docs'), { recursive: true });
  fs.writeFileSync(path.join(source, 'AGENTS.md'), 'old context\n');
  fs.writeFileSync(path.join(source, '.gitignore'), '/target/\n');
  fs.writeFileSync(path.join(source, 'docs', 'ROADMAP.md'), 'old roadmap\n');
  fs.mkdirSync(path.join(source, 'agents'), { recursive: true });
  fs.writeFileSync(path.join(source, 'agents', 'PROJECT.json'), JSON.stringify({
    roles: Object.fromEntries(roles.map(role => [role, { allowed_scope: [role + '/'] }])),
  }));
  fs.writeFileSync(path.join(source, 'agents', 'LOG.md'), '## W-001 · fixture\n');
  fs.writeFileSync(path.join(source, 'agents', 'README.md'), '| H-001 | fixture |\n');
  for (const role of roles) {
    fs.mkdirSync(path.join(source, 'agents', role), { recursive: true });
    fs.writeFileSync(path.join(source, 'agents', role, 'CURRENT.json'), JSON.stringify(checkpoint(role)));
    fs.writeFileSync(path.join(source, 'agents', role, 'NOTES.md'), '# fixture\n');
  }
  git(source, ['add', '.']);
  git(source, ['commit', '--quiet', '-m', 'fixture baseline']);
  git(source, ['worktree', 'add', '--detach', target, 'HEAD']);
  assert.match(git(source, ['worktree', 'list', '--porcelain']), /worktree .*linked/);

  fs.writeFileSync(path.join(source, 'AGENTS.md'), 'current AI context\n');
  fs.writeFileSync(path.join(source, 'docs', 'M3-M4-PLAN.md'), 'current plan\n');
  fs.mkdirSync(path.join(source, 'crates'), { recursive: true });
  fs.writeFileSync(path.join(source, 'crates', 'new.rs'), 'pub const CURRENT: bool = true;\n');
  fs.writeFileSync(path.join(source, 'agents', 'ds-reviewer', 'REVIEW.md'), 'current review\n');
  fs.writeFileSync(path.join(source, 'notes.txt'), 'unknown untracked files are not copied\n');
  fs.mkdirSync(path.join(source, 'target'), { recursive: true });
  fs.writeFileSync(path.join(source, 'target', 'local.json'), '{}\n');
  const active = checkpoint('gpt-reviewer');
  active.session = { id: 'source-active-session', started_at: '2026-11-03T00:00:00.000Z' };
  fs.writeFileSync(path.join(source, 'agents', 'gpt-reviewer', 'CURRENT.json'), JSON.stringify(active));
  const sourceStatus = git(source, ['status', '--porcelain', '--untracked-files=all']);

  const planned = bootstrapWorktree({ source, target, plan: true });
  assert.equal(planned.mode, 'plan');
  assert.equal(planned.files_written, 0);
  assert.equal(git(target, ['status', '--porcelain', '--untracked-files=all']), '');
  assert.ok(planned.copied_files.includes('docs/M3-M4-PLAN.md'));
  assert.ok(!planned.copied_files.includes('notes.txt'));
  assert.equal(planned.skipped_untracked_files, 1);

  const result = bootstrapWorktree({ source, target });
  assert.equal(result.coordination.active_sessions, 0);
  assert.deepEqual(result.sessions_reset, ['gpt-reviewer']);
  assert.equal(fs.readFileSync(path.join(target, 'AGENTS.md'), 'utf8'), 'current AI context\n');
  assert.equal(fs.readFileSync(path.join(target, 'docs', 'M3-M4-PLAN.md'), 'utf8'), 'current plan\n');
  assert.equal(fs.readFileSync(path.join(target, 'crates', 'new.rs'), 'utf8'), 'pub const CURRENT: bool = true;\n');
  assert.equal(fs.existsSync(path.join(target, 'notes.txt')), false);
  assert.equal(fs.existsSync(path.join(target, 'target', 'local.json')), false);
  assert.equal(fs.existsSync(path.join(target, 'target', 'ai-worktree', 'bootstrap.json')), true);
  assert.equal(git(source, ['status', '--porcelain', '--untracked-files=all']), sourceStatus);

  const sourceState = JSON.parse(fs.readFileSync(path.join(source, 'agents', 'gpt-reviewer', 'CURRENT.json'), 'utf8'));
  const targetState = JSON.parse(fs.readFileSync(path.join(target, 'agents', 'gpt-reviewer', 'CURRENT.json'), 'utf8'));
  assert.equal(sourceState.session.id, 'source-active-session');
  assert.equal(sourceState.revision, 9);
  assert.equal(targetState.session, null);
  assert.equal(targetState.handoff.worktree_snapshot.active_session_not_transferred, true);
  const coordinator = new Coordinator(target);
  assert.equal(coordinator.check().active_sessions, 0);
  assert.equal(coordinator.workspace().root, target);
  coordinator.claim('gpt-reviewer', 9);
  assert.equal(JSON.parse(fs.readFileSync(path.join(source, 'agents', 'gpt-reviewer', 'CURRENT.json'), 'utf8')).revision, 9);
  assert.throws(() => bootstrapWorktree({ source, target }), /must be clean/);

  for (const name of ['docs/M3-M4-PLAN.md', 'frontend/src/new.ts', 'agents/ds-reviewer/REVIEW.md']) {
    assert.equal(isTransferableSource(name), true);
  }
  for (const name of ['target/x', 'frontend/node_modules/a', '.env', 'docs/token.txt', '../outside', 'C:\\outside']) {
    assert.equal(isTransferableSource(name), false);
  }
});
