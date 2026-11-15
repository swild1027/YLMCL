import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { Mailbox, openMailbox } from './comm.mjs';

function fixture(t) {
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'ylmcl-comm-'));
  t.after(() => fs.rmSync(directory, { recursive: true, force: true }));
  return directory;
}

test('messages from separate writers remain distinct; peek is read-only and read consumes once', t => {
  const directory = fixture(t), first = new Mailbox(directory), second = new Mailbox(directory);
  const a = first.send('leader', 'ds-executor', 'Use current interfaces.');
  const b = second.send('gpt-executor', 'ds-executor', 'Consumer ready.');
  assert.notEqual(a, b);
  assert.equal(first.peek('ds-executor').length, 2);
  assert.equal(first.peek('ds-executor').length, 2);
  assert.deepEqual(second.read('ds-executor').map(m => m.id).sort(), [a, b].sort());
  assert.deepEqual(first.read('ds-executor'), []);
  assert.deepEqual(first.peek('leader'), []);
});

test('cleanup removes only read messages after retention; unread and unrelated files survive', t => {
  const mailbox = new Mailbox(fixture(t));
  mailbox.send('leader', 'ds-executor', 'Read this.');
  mailbox.read('ds-executor');
  const unread = mailbox.send('leader', 'ds-executor', 'Still pending.');
  const unrelated = path.join(mailbox.directory, 'ds-executor', 'notes.md');
  fs.writeFileSync(unrelated, 'Keep unrelated data.');
  assert.equal(mailbox.prune(), 0);
  assert.equal(mailbox.prune(Date.now() + 25 * 60 * 60 * 1000), 1);
  assert.equal(mailbox.peek('ds-executor')[0].id, unread);
  assert.equal(fs.readFileSync(unrelated, 'utf8'), 'Keep unrelated data.');
  assert.throws(() => mailbox.send('leader', '../outside', 'Invalid recipient'), /Unknown role/);
});

test('real linked worktrees share the mailbox without Git commits or copied CURRENT files', t => {
  const directory = fixture(t), root = path.join(directory, 'main'), linked = path.join(directory, 'linked');
  fs.mkdirSync(root);
  const git = args => execFileSync('git', args, { cwd: root, stdio: 'pipe', windowsHide: true });
  git(['init', '-b', 'main']);
  git(['-c', 'user.name=Test', '-c', 'user.email=test@example.invalid', 'commit', '--allow-empty', '-m', 'fixture']);
  git(['worktree', 'add', '-b', 'feature', linked]);
  const mainMailbox = openMailbox(root), linkedMailbox = openMailbox(linked);
  assert.equal(linkedMailbox.directory, mainMailbox.directory);
  mainMailbox.send('leader', 'all', 'Shared design note.');
  assert.equal(linkedMailbox.read('gpt-executor')[0].text, 'Shared design note.');
  assert.equal(mainMailbox.peek('ds-executor').length, 1);
  linkedMailbox.send('ds-executor', 'all', 'Routine delivery for peers.');
  assert.equal(mainMailbox.peek('leader').length, 0, 'routine broadcasts do not notify leader');
  assert.equal(mainMailbox.read('gpt-executor')[0].from, 'ds-executor');
  assert.equal(mainMailbox.peek('ds-reviewer').length, 2);
  assert.equal(git(['status', '--porcelain']).toString(), '');
});
