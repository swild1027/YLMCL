#!/usr/bin/env node
// Restore the one downloaded archive omitted from the GitHub source snapshot.
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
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
  return prepareArchive(directory, name, [url], source.bytes, source.sha256, fetchPack);
}

async function prepareArchive(directory, name, urls, size, sha256, fetchArchive = fetch) {
  const file = path.join(directory, name);
  const verify = data => {
    if (data.length !== size || createHash('sha256').update(data).digest('hex') !== sha256) {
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

  let response;
  let lastError;
  for (const url of urls) {
    try {
      const reply = await fetchArchive(url, { redirect: 'error', signal: AbortSignal.timeout(25_000) });
      if (!reply.ok || !reply.body) throw new Error(`M4 download failed (HTTP ${reply.status})`);
      response = reply;
      break;
    } catch (error) {
      lastError = error;
    }
  }
  if (!response) throw lastError;
  const chunks = [];
  let received = 0;
  for await (const chunk of response.body) {
    received += chunk.byteLength;
    if (received > size) throw new Error('M4 download exceeds the locked size');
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

async function restoreUpstreamDocuments(directory) {
  const samples = JSON.parse(await fs.readFile(path.join(directory, 'sources.json'), 'utf8')).samples;
  const cached = path.join(directory, '.downloads');
  await fs.mkdir(cached, { recursive: true });
  await Promise.all(samples.filter(sample => sample.installer_url).map(async sample => {
    const members = [[sample.install_profile, sample.install_profile_sha256],
      [sample.version_document, sample.version_sha256]];
    if (members.some(([name, digest]) => !/^[\w.-]+\/[\w.-]+\.json$/.test(name) || name.includes('..')
        || !/^[a-f0-9]{64}$/.test(digest))) throw new Error('Invalid M4 member provenance');
    const ready = await Promise.all(members.map(async ([name, digest]) => {
      const data = await fs.readFile(path.join(directory, name)).catch(error => {
        if (error.code === 'ENOENT') return undefined;
        throw error;
      });
      if (!data) return false;
      if (createHash('sha256').update(data).digest('hex') !== digest) {
        throw new Error(`Refusing to overwrite changed fixture: ${name}`);
      }
      return true;
    }));
    if (ready.every(Boolean)) return;
    const url = new URL(sample.installer_url);
    const origins = ['https://maven.minecraftforge.net', 'https://maven.neoforged.net'];
    const name = path.posix.basename(url.pathname);
    if (!origins.includes(url.origin) || url.username || url.password
        || !/^[\w.-]+-installer\.jar$/.test(name)
        || !Number.isSafeInteger(sample.installer_bytes) || sample.installer_bytes < 1 || sample.installer_bytes > 20 * 1024 ** 2
        || !/^[a-f0-9]{64}$/.test(sample.installer_sha256)) {
      throw new Error('Invalid M4 installer provenance');
    }
    const urls = [url];
    if (url.origin === origins[1] && url.pathname.startsWith('/releases/')) {
      urls.push(new URL(url.pathname.replace('/releases/', '/maven/'), 'https://bmclapi2.bangbang93.com'));
      urls.push(new URL(url.pathname.replace('/releases/', '/bmclapi/'), 'https://mirrors.cernet.edu.cn'));
    }
    await prepareArchive(cached, name, urls, sample.installer_bytes, sample.installer_sha256);
  }));
  execFileSync(process.env.YLMCL_FIXTURE_PYTHON || 'python', [
    fileURLToPath(new URL('./unpack-test-fixtures.py', import.meta.url)), directory,
  ], { stdio: 'inherit' });
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    const directory = fileURLToPath(new URL('../fixtures/m4/', import.meta.url));
    const { file, downloaded } = await preparePack(directory);
    console.log(`${downloaded ? 'Restored and verified' : 'Verified'} ${file}`);
    await restoreUpstreamDocuments(directory);
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
