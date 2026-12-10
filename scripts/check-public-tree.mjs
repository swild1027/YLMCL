// Validate a prospective source tree. This is not a history or license audit.
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

const knownBinaries = new Set([
  'server-adapters/jvm/YLMCL-Capture.jar',
  'desktop-gpui/src/portrait/native_mesh.ps.cso',
  'desktop-gpui/src/portrait/native_mesh.vs.cso',
  'fixtures/gpui-pack-maintenance/candidate.mrpack',
  'fixtures/gpui-pack-maintenance/original.mrpack',
  'fixtures/pack-auth/curseforge-minimal.zip',
  'fixtures/pack-auth/no-manifest.zip',
]);

const reviewedBytes = JSON.parse(readFileSync(new URL('./public-assets/reviewed-media.json', import.meta.url), 'utf8'));
// Pin precisely the original-look files already adopted on public main.
// This is a checkout-integrity exception, not a media authorization decision.
const firstPublicBytes = JSON.parse(readFileSync(new URL('./public-assets/first-public-media.json', import.meta.url), 'utf8'));
const mediaFile = /\.(?:png|jpe?g|webp|gif|bmp|ico|svgz?|avif|mp[34]|webm|wav|ogg|ttf|otf|woff2?|jar|cso|zip|mrpack)$/i;

export function mediaProblem(path, oid) {
  return mediaFile.test(path) && reviewedBytes[path] !== oid && firstPublicBytes[path] !== oid
    ? 'media bytes do not match the reviewed source inventory' : null;
}

export function problem(path, mode, size) {
  if (mode === '160000') return 'review the external submodule separately';
  if (mode === '120000') return 'review symlink target before tracking';
  if (size > 50 * 1024 ** 2) return 'source blob exceeds 50 MiB';
  if (/(^|\/)(?:node_modules|target|preview-data|data-rust|\.minecraft|playerdata|saves)(?:\/|$)/i.test(path) ||
      /(^|\/)(?:\.env(?!\.example$)|\.git-credentials$|(?:launcher_)?accounts\.json$|repository\.key$|level\.dat$|servers\.dat$)/i.test(path) ||
      /\.(?:pem|pfx|p12|key|kdbx|keystore|jks|ppk|etl|dmp|jfr|mca|log)$/i.test(path)) {
    return 'local data, diagnostic output or credential path';
  }
  if (/\.(?:jar|cso|zip|mrpack|7z|rar|exe|dll|msi|tar|tgz)$/i.test(path) && !knownBinaries.has(path)) {
    return 'review archive/binary provenance before tracking';
  }
  return null;
}

export function run(revision) {
  const tree = execFileSync('git', ['rev-parse', '--verify', '--end-of-options', `${revision}^{tree}`], { encoding: 'utf8' }).trim();
  const records = execFileSync('git', ['ls-tree', '-r', '-l', '-z', tree], { encoding: 'utf8' }).split('\0').filter(Boolean);
  let failures = 0;
  for (const record of records) {
    const tab = record.indexOf('\t');
    const [mode, , oid, size] = record.slice(0, tab).trim().split(/\s+/);
    const file = record.slice(tab + 1);
    const reason = problem(file, mode, Number(size)) ?? mediaProblem(file, oid);
    if (reason) {
      console.error(`${JSON.stringify(file)}: ${reason}`);
      failures++;
    }
  }
  if (!failures) console.log(`Source tree: ${records.length} entries checked (history and licenses not checked).`);
  return failures ? 1 : 0;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  process.exitCode = run(process.argv[2] ?? 'HEAD');
}
