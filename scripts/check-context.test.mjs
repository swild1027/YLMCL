import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import crypto from 'node:crypto';
import { checkContext, instructionErrors } from './check-context.mjs';

function fixture(t) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'ylmcl-context-check-'));
  t.after(() => {
    assert.equal(path.dirname(root), os.tmpdir());
    assert.ok(path.basename(root).startsWith('ylmcl-context-check-'));
    fs.rmSync(root, { recursive: true });
  });
  fs.mkdirSync(path.join(root, 'docs/archive'), { recursive: true });
  fs.writeFileSync(path.join(root, 'docs/archive/evidence.md'), '# 原证据\n');
  const sha = crypto.createHash('sha256').update('# 原证据\n').digest('hex');
  fs.writeFileSync(path.join(root, 'manifest.json'), JSON.stringify({ schema_version: 1, files: [{
    source_commit: 'a'.repeat(40), source_path: 'original.md', archive_path: 'docs/archive/evidence.md', source_sha256: sha, archive_sha256: sha,
  }] }));
  fs.writeFileSync(path.join(root, 'README.md'), '[证据](docs/archive/evidence.md#原证据)\n[外部](https://example.invalid/page)\n');
  return { root, options: { documents: ['README.md'], manifest: 'manifest.json' } };
}
test('current navigation and independent archived evidence work without historical Git objects', t => {
  const { root, options } = fixture(t);
  assert.deepEqual(checkContext(root, options), { documents: 1, links: 1, sources: 1, archives: 1, errors: [] });
});
test('missing target, stale section and altered evidence are actionable failures', t => {
  const { root, options } = fixture(t);
  fs.appendFileSync(path.join(root, 'README.md'), '[失效](missing.md)\n[旧章节](docs/archive/evidence.md#旧章节)\n');
  fs.appendFileSync(path.join(root, 'docs/archive/evidence.md'), 'changed\n');
  const { errors } = checkContext(root, options);
  assert.equal(errors.length, 3);
  assert.ok(errors.some(e => e.includes('missing missing.md')));
  assert.ok(errors.some(e => e.includes('missing anchor')));
  assert.ok(errors.some(e => e.includes('archived bytes differ')));
});

test('context budget distinguishes auto-load instructions from human reference material', () => {
  const paths = ['AGENTS.md', 'docs/ARCHITECTURE.md', 'docs/archive/README.md', 'crates/helper/README.md'];
  assert.deepEqual(instructionErrors(paths, 1024), []);
  const extras = ['crates/helper/AGENTS.override.md', '.cursor/rules/native.mdc',
    '.agents/skills/ui/SKILL.md', '.github/copilot-instructions.md', '.claude/rules/ui.md'];
  const errors = instructionErrors([...paths, ...extras], 1025);
  for (const file of extras) assert.ok(errors.some(error => error.startsWith(file + ':')));
  assert.ok(errors.some(error => error.includes('1025 bytes')));
  assert.equal(errors.length, extras.length + 1);
});
