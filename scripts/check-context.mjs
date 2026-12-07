#!/usr/bin/env node
// Check current navigation and archived bytes; never scan caches or rewrite files.
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const rootInstructionBudget = 1024;

export function instructionErrors(paths, rootBytes) {
  const separatelyLoaded = file => /(?:^|\/)(?:AGENTS(?:\.override)?|CLAUDE|GEMINI|SKILL)\.md$/i.test(file)
    || /(?:^|\/)\.cursorrules$|\.mdc$/i.test(file)
    || /(?:^|\/)\.github\/(?:copilot-instructions\.md$|instructions\/)/i.test(file)
    || /(?:^|\/)\.(?:agents|claude|codex|cursor)\/(?:skills|rules|instructions)\//i.test(file);
  const errors = paths.filter(file => file !== 'AGENTS.md' && separatelyLoaded(file))
    .map(file => file + ': extra agent instruction surface; justify with a new ablation before changing the startup context');
  if (rootBytes > rootInstructionBudget) {
    errors.push('AGENTS.md: ' + rootBytes + ' bytes exceeds the ' + rootInstructionBudget + ' byte startup context budget');
  }
  return errors;
}

function indexedPaths(root) {
  return execFileSync('git', ['-C', root, 'ls-files', '--cached', '-z'], {
    maxBuffer: 16 * 1024 * 1024, encoding: 'utf8', windowsHide: true,
  }).split('\0').filter(Boolean);
}

const manifestPath = ['docs/archive/context-2026-11-05/manifest.json', 'docs/archive/2026-11-15-workspace/manifest.json'];
const markdown = p => p.endsWith('.md');
const entries = (root, dir) => fs.readdirSync(path.join(root, dir)).filter(markdown).map(p => `${dir}/${p}`);
function withoutCode(text) {
  return text.replace(/^\s*(`{3,}|~{3,})[^\n]*\n[\s\S]*?^\s*\1\s*$/gm, '');
}
function anchors(text) {
  const result = new Set(), counts = new Map();
  for (const match of withoutCode(text).matchAll(/^ {0,3}#{1,6}\s+(.+?)\s*#*\s*$/gm)) {
    const base = match[1].toLowerCase().replace(/[^\p{L}\p{M}\p{N}_\-\s]/gu, '').replace(/\s/g, '-');
    const n = counts.get(base) ?? 0;
    result.add(base + (n ? `-${n}` : '')); counts.set(base, n + 1);
  }
  for (const match of text.matchAll(/\bid=["']([^"']+)["']/g)) result.add(match[1]);
  return result;
}
function within(root, relative) {
  const full = path.resolve(root, relative), rel = path.relative(root, full);
  if (rel === '..' || rel.startsWith(`..${path.sep}`) || path.isAbsolute(rel)) throw new Error(`Outside repository: ${relative}`);
  return full;
}

export function checkContext(root, { documents, manifest = [], archiveRef } = {}) {
  root = path.resolve(root);
  const errors = [];
  documents ??= [
    'AGENTS.md', 'README.md', 'CONTRIBUTING.md',
    ...entries(root, 'agents'), ...entries(root, 'docs'),
    'docs/archive/README.md',
    'frontend/README.md', 'frontend/NATIVE-PERFORMANCE.md',
  ];
  let links = 0;
  for (const doc of new Set(documents)) {
    try {
      const text = withoutCode(fs.readFileSync(within(root, doc), 'utf8'));
      for (const match of text.matchAll(/!?\[[^\]\n]+\]\(\s*(<[^>]+>|[^\s)]+)(?:\s+"[^"]*")?\s*\)/g)) {
        const href = match[1].replace(/^<|>$/g, '');
        if (/^(?:[a-z][\w+.-]*:|\/\/)/i.test(href)) continue;
        const [target, fragment] = href.split('#');
        const relative = target ? path.join(path.dirname(doc), decodeURIComponent(target)) : doc;
        const full = within(root, relative);
        links++;
        if (!fs.existsSync(full)) errors.push(`${doc}: missing ${href}`);
        else if (fragment && markdown(full) && !anchors(fs.readFileSync(full, 'utf8')).has(decodeURIComponent(fragment))) {
          errors.push(`${doc}: missing anchor ${href}`);
        }
      }
    } catch (error) { errors.push(`${doc}: ${error.message}`); }
  }
  // A normal checkout (including shallow CI clones) checks the current tree.
  // Explicit historical verification reads immutable objects, not a second copy.
  const archivedBytes = relative => {
    const full = within(root, relative);
    return archiveRef
      ? execFileSync('git', ['-C', root, 'show', archiveRef + ':' + relative], { maxBuffer: 32 * 1024 * 1024 })
      : fs.readFileSync(full);
  };
  let files = [];
  const manifests = Array.isArray(manifest) ? manifest : [manifest];
  for (const manifestFile of manifests) try {
    const index = JSON.parse(archivedBytes(manifestFile).toString('utf8'));
    if (index.schema_version !== 1 || !Array.isArray(index.files)) throw new Error('Invalid archive manifest schema');
    files.push(...index.files);
    for (const entry of index.files) {
      if (!/^[a-f0-9]{40}$/.test(entry.source_commit) || !/^[a-f0-9]{64}$/.test(entry.source_sha256)
        || !entry.source_path || !entry.archive_path?.startsWith('docs/archive/')) throw new Error('Invalid archive source/path/digest');
      within(root, entry.source_path);
      const actual = crypto.createHash('sha256').update(archivedBytes(entry.archive_path)).digest('hex');
      if (actual !== entry.archive_sha256) errors.push(`${entry.archive_path}: archived bytes differ from manifest`);
    }
  } catch (error) { errors.push(`${manifestFile}: ${error.message}`); }
  return { documents: new Set(documents).size, links, sources: files.length, archives: new Set(files.map(e => e.archive_path)).size, errors };
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const historical = process.argv.includes('--historical')
    ? { manifest: manifestPath, archiveRef: '9b73dc7d14bb800d039a12c5e8aa52ac9234b32a' } : {};
  const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
  try {
    const indexed = indexedPaths(root);
    const documents = indexed.filter(file => markdown(file)
      && (!file.startsWith('docs/archive/') || file === 'docs/archive/README.md'));
    const result = checkContext(root, { ...historical, documents });
    if (!historical.archiveRef) result.errors.push(...instructionErrors(indexed, fs.statSync(path.join(root, 'AGENTS.md')).size));
    console.log(JSON.stringify(result, null, 2));
    process.exitCode = result.errors.length ? 1 : 0;
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
