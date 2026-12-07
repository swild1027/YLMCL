#!/usr/bin/env node
// Restore the one downloaded archive omitted from the GitHub source snapshot.
import { createHash } from 'node:crypto';
import fs from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import path from 'node:path';

export async function preparePack(directory, fetchPack = fetch) {
  const name = 'fabulously-optimized-5.4.1.mrpack';
  const source = JSON.parse(await fs.readFile(path.join(directory, 'sources.json'), 'utf8'))
    .samples.find(sample => sample.kind === 'modrinth-mrpack' && sample.file === name);
  if (!source || !Number.isSafeInteger(source.bytes) || source.bytes < 1 || source.bytes > 1024 ** 2
      || !/^[a-f0-9]{64}$/.test(source.sha256)) throw new Error('Invalid M4 archive provenance');
  const url = new URL(source.source_url);
  if (url.origin !== 'https://cdn.modrinth.com' || url.username || url.password) {
    throw new Error('M4 archive must use the documented Modrinth CDN');
  }
  const file = path.join(directory, name);
  const verify = data => {
    if (data.length !== source.bytes || createHash('sha256').update(data).digest('hex') !== source.sha256) {
      throw new Error(`M4 archive does not match the locked size and SHA-256: ${file}`);
    }
  };
  let existing;
  try { existing = await fs.readFile(file); } catch (error) {
    if (error.code !== 'ENOENT') throw error;
  }
  if (existing) {
    verify(existing);
    return { file, downloaded: false };
  }

  const response = await fetchPack(url, { redirect: 'error', signal: AbortSignal.timeout(30_000) });
  if (!response.ok || !response.body) throw new Error(`M4 download failed (HTTP ${response.status})`);
  const chunks = [];
  let received = 0;
  for await (const chunk of response.body) {
    received += chunk.byteLength;
    if (received > source.bytes) throw new Error('M4 download exceeds the locked size');
    chunks.push(chunk);
  }
  const data = Buffer.concat(chunks);
  verify(data);
  const temp = await fs.mkdtemp(path.join(directory, '.m4-'));
  const staged = path.join(temp, name);
  try {
    await fs.writeFile(staged, data, { flag: 'wx' });
    try { await fs.link(staged, file); } catch (error) {
      if (error.code !== 'EEXIST') throw error;
      verify(await fs.readFile(file));
      return { file, downloaded: false };
    }
    return { file, downloaded: true };
  } finally {
    await fs.rm(staged, { force: true });
    await fs.rmdir(temp);
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    const directory = fileURLToPath(new URL('../fixtures/m4/', import.meta.url));
    const { file, downloaded } = await preparePack(directory);
    console.log(`${downloaded ? 'Restored and verified' : 'Verified'} ${file}`);
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
