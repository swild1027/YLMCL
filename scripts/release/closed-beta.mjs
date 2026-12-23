// Local Windows x64 package for a single closed playtest. No QA channel,
// persistent signing keys, credentials, uploads or public-release manifests.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash, generateKeyPairSync, verify } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { packServerSuite } from '../pack-server-suite.mjs';

const [destination, jdk, spigot, luck] = process.argv.slice(2);
assert(process.platform === 'win32' && process.arch === 'x64', 'Requires Windows x64');
assert(destination && jdk && spigot && luck,
  'node scripts/release/closed-beta.mjs <new directory> <JDK 21> <Spigot API> <LuckPerms API>');
const root = fs.realpathSync(fileURLToPath(new URL('../..', import.meta.url)));
const output = path.resolve(destination);
const outside = dir => {
  const relative = path.relative(root, dir);
  return path.isAbsolute(relative) || relative === '..' || relative.startsWith('..' + path.sep);
};
const parent = fs.realpathSync(path.dirname(output));
assert(outside(parent) && !fs.existsSync(output), 'Use a new output folder outside the source tree');
const input = [jdk, spigot, luck].map(p => fs.realpathSync(p));
const env = { ...process.env };
const run = (bin, args, capture = false) => execFileSync(bin, args, {
  cwd: root, windowsHide: true, env, encoding: 'utf8', maxBuffer: 16 * 1024 ** 2,
  stdio: capture ? ['ignore', 'pipe', 'inherit'] : 'inherit',
});
const git = (...args) => run('git', args, true).trim();
const revision = git('rev-parse', 'HEAD');
assert.match(revision, /^[0-9a-f]{40}$/);
const checkSource = () => {
  assert.equal(git('rev-parse', 'HEAD'), revision, 'Commit changed during assembly');
  assert.equal(git('status', '--porcelain', '--untracked-files=normal'), '', 'Commit source changes first');
};
checkSource();
const version = file => fs.readFileSync(path.join(root, file, 'Cargo.toml'), 'utf8')
  .match(/^version = "([0-9]+\.[0-9]+\.[0-9]+-beta\.[1-9][0-9]*)"/m)?.[1];
const release = version('desktop-gpui');
assert(release && release === version('crates/ylmcl-session') &&
  release === version('crates/ylmcl-server-suite'), 'Closed beta components must be built together');
const sha = file => createHash('sha256').update(fs.readFileSync(file)).digest('hex');
const target = path.resolve(env.CARGO_TARGET_DIR || path.join(root, 'target', 'closed-beta'));
const binary = name => path.join(target, 'release', name + '.exe');
const cargo = (...args) => run('cargo', ['+1.100.0', 'build', '--release', '--frozen', '--target-dir', target, ...args]);
const python = env.YLMCL_FIXTURE_PYTHON || 'python';
const node = (...args) => run(process.execPath, args);
for (const name of Object.keys(env)) {
  if (/^(YLMCL_.*|RUSTFLAGS|CARGO_ENCODED_RUSTFLAGS|CARGO_BUILD_TARGET|CARGO_PROFILE_RELEASE_.*)$/i.test(name)) delete env[name];
}
Object.assign(env, {
  YLMCL_CLOSED_BETA: '1', CARGO_NET_OFFLINE: 'true',
  CARGO_PROFILE_RELEASE_STRIP: 'symbols', CARGO_INCREMENTAL: '0',
  YLMCL_LAUNCHER_MIN_SUITE: '0.0.0', YLMCL_SUITE_MIN_LAUNCHER: '0.0.0',
  PYTHONUTF8: '1', PYTHONDONTWRITEBYTECODE: '1',
});
// Hide local developer paths without changing the paths of players' files.
const home = process.env.USERPROFILE;
env.CARGO_ENCODED_RUSTFLAGS = [
  [home, 'profile'], [path.join(home, '.rustup'), 'rust'],
  [path.join(home, '.cargo', 'registry'), 'cargo'], [target, 'build'], [root, 'ylmcl'],
].map(([from, to]) => '--remap-path-prefix=' + from + '=' + to).join('\x1f');
// Rust path mapping doesn't cover __FILE__ in native dependencies such as
// tree-sitter. Use the MSVC equivalent and verify both UTF-8 and UTF-16 later.
const mapNative = [path.join(home, '.cargo', 'registry'), root].map((p, i) =>
  '"/pathmap:' + p.replaceAll('\\', '/') + '=' + ['cargo','ylmcl'][i] + '"');
env.CC_SHELL_ESCAPED_FLAGS = '1';
for (const name of ['CFLAGS', 'CXXFLAGS']) {
  env[name + '_x86_64_pc_windows_msvc'] = ['/experimental:deterministic', ...mapNative].join(' ');
}
node('scripts/check-architecture.mjs', '--product');
const stage = fs.mkdtempSync(path.join(parent, '.ylmcl-beta-'));
const bridge = path.join(stage, 'YlmclPermissions.jar');
const suite = path.join(stage, 'suite.zip');
const scratchPair = path.join(stage, 'pair.zip');
const zipName = 'YLMCL-' + release + '-Windows-x64.zip';
const archive = path.join(stage, zipName);
const supervisor = binary('ylmcl-session-supervisor');
const launcher = binary('ylmcl-gpui');
const manager = binary('ylmcl-server-suite');

try {
  node('scripts/build-permission-bridge.mjs', ...input, bridge);
  cargo('-p', 'ylmcl-session', '-p', 'ylmcl-server-suite');
  const { privateKey, publicKey } = generateKeyPairSync('ed25519');
  const publicHex = Buffer.from(publicKey.export({format:'jwk'}).x, 'base64url').toString('hex');
  env.YLMCL_SUITE_PUBLIC_KEY = publicHex;
  env.YLMCL_BETA_SUPERVISOR_SHA256 = sha(supervisor);
  // packServerSuite verifies that the private key corresponds to the host key.
  packServerSuite(manager, privateKey, suite, bridge, publicHex, '0.0.0');
  cargo('--manifest-path', 'desktop-gpui/Cargo.toml', '--bin', 'ylmcl-gpui');
  assert.equal(sha(supervisor), env.YLMCL_BETA_SUPERVISOR_SHA256);
  const receipt = JSON.parse(run(python, ['scripts/release/beta_bundle.py',
    'pack', release, revision, launcher, supervisor, suite, scratchPair, archive], true));
  const [pair, sidecar] = JSON.parse(run(python, ['scripts/release/inspect.py', scratchPair, suite], true));
  assert.equal(pair.min_suite, '0.0.0');
  assert.equal(sidecar.version, release);
  assert(verify(null, Buffer.from(sidecar.payload, 'base64'), publicKey, Buffer.from(sidecar.signature, 'hex')));
  assert.equal(sidecar.inventory['ylmcl-server-suite.exe'].sha256, sha(manager));
  assert.equal(sidecar.inventory['YlmclPermissions.jar'].sha256, sha(bridge));
  assert.equal(pair.inventory['ylmcl-gpui.exe'].sha256, sha(launcher));
  assert.equal(pair.inventory['ylmcl-session-supervisor.exe'].sha256, sha(supervisor));
  assert.equal(receipt.sha256, sha(archive));
  checkSource();
  const proof = {version:release, revision, windowsSigned:false, onlineUpdates:false,
    suitePublicKey:publicHex, suiteSha256:sidecar.sha256, components:{...pair.inventory, ...sidecar.inventory},
    ...receipt};
  fs.writeFileSync(path.join(stage, 'build.json'), JSON.stringify(proof, null, 2) + '\n', {flag:'wx'});
  fs.writeFileSync(path.join(stage, 'SHA256SUMS.txt'), receipt.sha256 + '  ' + zipName + '\r\n', {flag:'wx'});
  for (const f of [bridge, scratchPair, suite]) fs.unlinkSync(f);
  assert(!fs.existsSync(output));
  fs.renameSync(stage, output);
  console.log('Player package', path.join(output, zipName), receipt.sha256);
} finally {
  // Do not recursively remove an unexpected file or a pre-existing directory.
  if (fs.existsSync(stage) && path.dirname(stage) === parent && fs.realpathSync(stage) === stage) {
    for (const file of [bridge, scratchPair, suite, archive, path.join(stage, 'build.json'), path.join(stage,'SHA256SUMS.txt')]) {
      if (fs.existsSync(file) && fs.lstatSync(file).isFile()) fs.unlinkSync(file);
    }
    fs.rmdirSync(stage);
  }
}
