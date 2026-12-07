import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { preparePack } from './prepare-test-fixtures.mjs';

async function fixture(t) {
  const directory = await fs.mkdtemp(path.join(os.tmpdir(), 'ylmcl-m4-fixture-'));
  t.after(() => fs.rm(directory, { recursive: true, force: true }));
  const body = Buffer.from('synthetic archive');
  const record = {
    kind: 'modrinth-mrpack',
    file: 'fabulously-optimized-5.4.1.mrpack',
    source_url: 'https://cdn.modrinth.com/synthetic.mrpack',
    bytes: body.length,
    sha256: createHash('sha256').update(body).digest('hex'),
  };
  await fs.writeFile(path.join(directory, 'sources.json'), JSON.stringify({ samples: [record] }));
  return { directory, body, record };
}

test('missing pack is verified and installed; a second run is offline', async t => {
  const { directory, body } = await fixture(t);
  const restored = await preparePack(directory, async url => {
    assert.equal(url.hostname, 'cdn.modrinth.com');
    return new Response(body);
  });
  assert.equal(restored.downloaded, true);
  assert.deepEqual(await fs.readFile(restored.file), body);
  assert.equal((await preparePack(directory, () => assert.fail('unexpected network request'))).downloaded, false);
});

test('refuses a corrupt, oversized or locally modified pack without replacing it', async t => {
  const { directory, body, record } = await fixture(t);
  const file = path.join(directory, record.file);
  await assert.rejects(preparePack(directory, async () => new Response(Buffer.alloc(body.length))), /SHA-256/);
  await assert.rejects(preparePack(directory, async () => new Response(Buffer.alloc(body.length + 1))), /locked size/);
  await assert.rejects(fs.stat(file), { code: 'ENOENT' });
  await fs.writeFile(file, 'keep local file');
  await assert.rejects(preparePack(directory, () => assert.fail('unexpected network request')), /SHA-256/);
  assert.equal(await fs.readFile(file, 'utf8'), 'keep local file');
});
