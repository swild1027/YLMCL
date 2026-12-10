// Do not let a merge bring private ancestors back into the public graph.
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

const anchors = new Set(JSON.parse(readFileSync(new URL('./public-history-roots.json', import.meta.url), 'utf8')));
const words = value => value.trim().split(/\s+/).filter(Boolean);

export function checkRoots(actual, allowed = anchors) {
  return actual.length === allowed.size && actual.every(root => allowed.has(root));
}

export function run(revision) {
  const git = (...args) => execFileSync('git', args, { encoding: 'utf8', env: { ...process.env, GIT_NO_REPLACE_OBJECTS: '1' } }).trim();
  if (git('rev-parse', '--is-shallow-repository') !== 'false') {
    throw new Error('Public history check requires a full checkout.');
  }
  const ref = git('rev-parse', '--verify', '--end-of-options', `${revision}^{commit}`);
  if (!checkRoots(words(git('rev-list', '--max-parents=0', ref)))) {
    throw new Error('Unexpected ancestry. Replay reviewed changes onto public main; do not merge the internal repository.');
  }
  console.log('Only the public history roots are reachable.');
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  run(process.argv[2] ?? 'HEAD');
}
