import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import crypto from 'node:crypto';
import { spawn } from 'node:child_process';
import { Coordinator, scopePath, conciseBrief } from './coord.mjs';

const roles = ['ds-executor', 'ds-reviewer', 'gpt-executor', 'leader'];

function fixture(t) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'ylmcl-coord-test-'));
  // Only a fresh, explicitly created fixture directory is recursively removed.
  t.after(() => {
    const resolved = fs.realpathSync(root);
    assert.equal(path.dirname(resolved), fs.realpathSync(os.tmpdir()));
    assert.ok(path.basename(resolved).startsWith('ylmcl-coord-test-'));
    fs.rmSync(resolved, { recursive: true });
  });
  fs.mkdirSync(path.join(root, 'agents'));
  fs.writeFileSync(path.join(root, 'agents', 'PROJECT.json'), JSON.stringify({ roles: Object.fromEntries(roles.map(r => [r, { allowed_scope: ['shared/', r + '/'] }])) }));
  fs.writeFileSync(path.join(root, 'agents', 'LOG.md'), '## W-007 · previous\n');
  fs.writeFileSync(path.join(root, 'agents', 'README.md'), '| H-001 | example |\n');
  for (const role of roles) {
    fs.mkdirSync(path.join(root, 'agents', role));
    fs.writeFileSync(path.join(root, 'agents', role, 'NOTES.md'), '# history\n');
    fs.writeFileSync(path.join(root, 'agents', role, 'CURRENT.json'), JSON.stringify({
      schema_version: 1, role, revision: 1, updated_at: '2026-10-30T00:00:00Z', baseline_commit: 'base', session: null,
      task: { id: role + '-task', stage: 'M1-0', status: 'in_progress', objective: 'finish the assigned slice', scope: [role + '/'], next_actions: ['inspect delta'], non_goals: [], completed: [], blockers: [], dependencies: [] },
      read_next: [], evidence: [], working_copy: { attribution: 'unconfirmed', paths: [] }, handoff: { summary: 'initial', last_log: 'W-007' },
    }));
  }
  return new Coordinator(root);
}

test('brief preserves write gates and a full recovery path without mutating history', t => {
  const c = fixture(t), state = c.claim('ds-executor', 1);
  state.task.completed = Array.from({length:80}, (_, i) => `old result ${i}`);
  const full = {identity:'ds-executor', checkpoint:state, workspace:{head:'new',dirty:' M shared/file'}, warnings:['baseline differs']};
  const before = JSON.stringify(full), brief = conciseBrief(full);
  assert.equal(JSON.stringify(full), before);
  assert.deepEqual(brief.checkpoint.session, state.session);
  assert.equal(brief.checkpoint.revision, state.revision);
  assert.deepEqual(brief.checkpoint.task.scope, state.task.scope);
  assert.deepEqual(brief.checkpoint.task.blockers, state.task.blockers);
  assert.deepEqual(brief.workspace, full.workspace);
  assert.deepEqual(brief.warnings, full.warnings);
  assert.equal(brief.checkpoint.task.completed, undefined);
  assert.equal(brief.detail_sources.checkpoint, 'agents/ds-executor/CURRENT.json');
  assert.match(brief.detail_sources.full_command, /--full$/);
  assert.ok(JSON.stringify(brief).length < before.length);
});

test('decision ids remain unique across old tables and readable headings', t => {
  const c = fixture(t), filename = path.join(c.root, 'agents', 'README.md');
  fs.writeFileSync(filename, '| H-001 | old decision |\n### H-002 · new decision\n');
  assert.equal(c.check().roles, 4);
  fs.appendFileSync(filename, '### H-001 · duplicate\n');
  assert.throws(() => c.check(), /Duplicate record ids/);
});

test('one active session and optimistic revision reject concurrent/stale claims', t => {
  const c = fixture(t), s = c.claim('ds-executor', 1);
  assert.equal(s.revision, 2);
  assert.throws(() => c.claim('ds-executor', 1), /Revision/);
  assert.throws(() => c.claim('ds-executor', 2), /Active role/);
  assert.equal(c.check().active_sessions, 1);
});

test('two real processes racing to claim the same revision get exactly one writer', async t => {
  const c = fixture(t);
  const moduleUrl = new URL('./coord.mjs', import.meta.url).href;
  const source = `import {Coordinator} from ${JSON.stringify(moduleUrl)}; try { const s=new Coordinator(process.argv[1]).claim('ds-executor',1); console.log(s.revision); } catch(e) { console.error(e.message); process.exitCode=1; }`;
  const attempt = () => new Promise((resolve, reject) => {
    const child = spawn(process.execPath, ['--input-type=module', '-e', source, c.root], { windowsHide: true });
    let output = '';
    child.stdout.on('data', b => { output += b; });
    child.stderr.on('data', b => { output += b; });
    child.on('error', reject);
    child.on('close', code => resolve({ code, output }));
  });
  const results = await Promise.all([attempt(), attempt()]);
  assert.equal(results.filter(r => r.code === 0).length, 1);
  assert.equal(results.filter(r => r.code === 1).length, 1);
  assert.match(results.find(r => r.code === 1).output, /guard exists|Revision changed|Active role/);
  assert.equal(c.state('ds-executor').revision, 2);
  assert.equal(c.check().active_sessions, 1);
});

test('replacement requires stopped attestation; previous token cannot checkpoint, record or release', t => {
  const c = fixture(t), old = c.claim('ds-executor', 1);
  assert.throws(() => c.claim('ds-executor', 2, { previous: old.session.id, stopped: false, reason: 'replacement' }), /confirmed stopped/);
  const next = c.claim('ds-executor', 2, { previous: old.session.id, stopped: true, reason: 'user replaced stopped session' });
  assert.notEqual(old.session.id, next.session.id);
  assert.throws(() => c.checkpoint('ds-executor', old.session.id, 3, {}), /Stale/);
  assert.throws(() => c.checkpoint('ds-executor', old.session.id, 3, {}, true), /Stale/);
  assert.throws(() => c.record('ds-executor', old.session.id, 3, {}), /Stale/);
});

test('checkpoint CAS preserves other roles and invalidates previous revision', t => {
  const c = fixture(t), s = c.claim('ds-executor', 1), other = fs.readFileSync(c.statePath('gpt-executor'), 'utf8');
  c.checkpoint('ds-executor', s.session.id, 2, { handoff: { summary: 'new facts', last_log: 'W-007' } });
  assert.throws(() => c.checkpoint('ds-executor', s.session.id, 2, {}), /Revision/);
  assert.equal(fs.readFileSync(c.statePath('gpt-executor'), 'utf8'), other);
  assert.equal(c.state('ds-executor').handoff.summary, 'new facts');
});

test('scope conflicts are rejected across roles and can be acquired after release', t => {
  const c = fixture(t), a = c.claim('ds-executor', 1), b = c.claim('gpt-executor', 1);
  c.checkpoint('ds-executor', a.session.id, 2, { task: { ...a.task, scope: ['shared/'] } });
  assert.throws(() => c.checkpoint('gpt-executor', b.session.id, 2, { task: { ...b.task, scope: ['shared/file.rs'] } }), /Scope conflicts/);
  c.checkpoint('ds-executor', a.session.id, 3, {}, true);
  c.checkpoint('gpt-executor', b.session.id, 2, { task: { ...b.task, scope: ['shared/file.rs'] } });
  assert.equal(c.state('ds-executor').session, null);
});

test('unsafe paths, out-of-bound scopes and protected fields fail without writing', t => {
  const c = fixture(t), s = c.claim('ds-executor', 1);
  for (const p of ['../outside/', '/absolute', 'C:/Windows/', 'a/../../b', '.git/', '.GIT/config', 'a//b', 'a\\b', 'a/*']) assert.throws(() => scopePath(p));
  assert.throws(() => c.checkpoint('ds-executor', s.session.id, 2, { revision: 50 }), /Protected/);
  assert.throws(() => c.checkpoint('ds-executor', s.session.id, 2, { task: { ...s.task, scope: ['foreign/'] } }), /outside/);
  assert.equal(c.state('ds-executor').revision, 2);
});

test('leader can own any concrete repository scope without weakening other roles', t => {
  const c = fixture(t), s = c.claim('leader', 1);
  const next = c.checkpoint('leader', s.session.id, 2, { task: { ...s.task, scope: ['foreign/file.txt'] } });
  assert.deepEqual(next.task.scope, ['foreign/file.txt']);
  assert.equal(c.state('leader').revision, 3);
});

test('existing command guard is never stolen because it looks old', t => {
  const c = fixture(t);
  fs.writeFileSync(c.lock, '{"pid":1,"created_at":"1900-01-01"}');
  assert.throws(() => c.claim('ds-executor', 1), /no timed takeover/);
  assert.equal(c.state('ds-executor').revision, 1);
  assert.ok(fs.existsSync(c.lock));
});

test('record chooses current maximum, writes both indexes and advances checkpoint', t => {
  const c = fixture(t), s = c.claim('leader', 1);
  const entry = { title: 'audit', changes: 'docs', findings: 'facts', conclusion: '8 passed / 0 failed', remaining: 'GUI unverified', next: 'review delivery', impact: 'handoff', evidence: 'command and result' };
  const result = c.record('leader', s.session.id, 2, entry);
  assert.equal(result.id, 'W-008');
  assert.ok(fs.readFileSync(path.join(c.directory, 'LOG.md'), 'utf8').includes('## W-008'));
  assert.ok(fs.readFileSync(path.join(c.directory, 'leader', 'NOTES.md'), 'utf8').includes('## W-008'));
  assert.equal(c.state('leader').handoff.last_log, 'W-008');
  assert.equal(c.check().pending_record, false);
});

test('interrupted partial record recovers once without truncating later foreign append', t => {
  const c = fixture(t), s = c.claim('leader', 1);
  const logFile = path.join(c.directory, 'LOG.md'), notesFile = path.join(c.directory, 'leader', 'NOTES.md');
  const logBefore = fs.readFileSync(logFile), notesBefore = fs.readFileSync(notesFile);
  const log = '\n## W-008 · recovered\n', notes = '\n## W-008 · recovered note\n';
  const state = { ...s, revision: 3, handoff: { ...s.handoff, last_log: 'W-008' } };
  const before = b => ({ bytes: b.length, sha256: crypto.createHash('sha256').update(b).digest('hex') });
  fs.writeFileSync(c.pending, JSON.stringify({ role: s.role, id: 'W-008', before_revision: 2, state, log_before: before(logBefore), notes_before: before(notesBefore), log, notes }));
  fs.appendFileSync(logFile, log + '## W-009 · foreign completed append\n');
  fs.appendFileSync(notesFile, notes.slice(0, 8));
  c.guarded(() => {});
  c.guarded(() => {});
  assert.equal(fs.readFileSync(logFile, 'utf8').match(/## W-008/g).length, 1);
  assert.ok(fs.readFileSync(logFile, 'utf8').includes('W-009'));
  assert.ok(fs.readFileSync(notesFile, 'utf8').endsWith(notes));
  assert.equal(c.state(s.role).revision, 3);
});

test('conflicting append is preserved and leaves recovery journal for investigation', t => {
  const c = fixture(t), s = c.claim('leader', 1);
  const logFile = path.join(c.directory, 'LOG.md'), notesFile = path.join(c.directory, s.role, 'NOTES.md');
  const logBefore = fs.readFileSync(logFile), notesBefore = fs.readFileSync(notesFile);
  const before = b => ({ bytes: b.length, sha256: crypto.createHash('sha256').update(b).digest('hex') });
  fs.writeFileSync(c.pending, JSON.stringify({ role: s.role, id: 'W-008', before_revision: 2, state: { ...s, revision: 3 }, log_before: before(logBefore), notes_before: before(notesBefore), log: '\n## W-008 · mine\n', notes: 'notes' }));
  fs.appendFileSync(logFile, '\n## W-008 · somebody else\n');
  const actual = fs.readFileSync(logFile, 'utf8');
  assert.throws(() => c.guarded(() => {}), /collision/);
  assert.equal(fs.readFileSync(logFile, 'utf8'), actual);
  assert.ok(fs.existsSync(c.pending));
});
