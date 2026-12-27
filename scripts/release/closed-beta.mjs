// Local Windows x64 package for a single closed playtest. No QA channel,
// persistent signing keys, credentials, uploads or public-release manifests.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash, createPublicKey, generateKeyPairSync, verify } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { packServerSuite } from '../pack-server-suite.mjs';

const [destination, ...sources] = process.argv.slice(2);
const clientFix = sources[0] === '--client-fix';
assert(process.platform === 'win32' && process.arch === 'x64', 'Requires Windows x64');
assert(destination && sources.length === 3 && sources.every(Boolean),
  'closed-beta.mjs <output> <JDK 21> <Spigot API> <LuckPerms API> or <output> --client-fix <trusted build.json> <prior package directory>');
const root = fs.realpathSync(fileURLToPath(new URL('../..', import.meta.url)));
const output = path.resolve(destination);
const outside = dir => {
  const relative = path.relative(root, dir);
  return path.isAbsolute(relative) || relative === '..' || relative.startsWith('..' + path.sep);
};
const parent = fs.realpathSync(path.dirname(output));
assert(outside(parent) && !fs.existsSync(output), 'Use a new output folder outside the source tree');
const input = sources.slice(clientFix ? 1 : 0).map(p => fs.realpathSync(p));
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
const product = fs.readFileSync(path.join(root, 'scripts/release/product-version.txt'), 'utf8').trim();
assert.match(product, /^\d+\.\d+(?:\.\d+)?$/);
assert(release && release === version('crates/ylmcl-session') &&
  release === version('crates/ylmcl-server-suite'), 'Closed beta components must be built together');
const sha = file => createHash('sha256').update(fs.readFileSync(file)).digest('hex');
// Keep the existing trust relationship only for a fix to the same client.
// The receipt must come from the developer's own earlier build.
const prior = clientFix ? JSON.parse(fs.readFileSync(input[0], 'utf8')) : null;
if (clientFix) {
  assert(prior?.version === release && prior.onlineUpdates === false && prior.windowsSigned === false);
  assert.match(prior.revision, /^[a-f0-9]{40}$/);
  assert.match(prior.suitePublicKey, /^[a-f0-9]{64}$/);
  git('merge-base', '--is-ancestor', prior.revision, revision);
  assert.equal(git('diff', '--name-only', prior.revision, revision, '--',
    'crates/ylmcl-session', 'crates/ylmcl-server-suite', 'crates/ylmcl-suite-ipc',
    'crates/ylmcl-contract', 'crates/ylmcl-desktop-host', 'scripts/pack-server-suite.mjs'),
    '', 'Session, suite or protocol changed. Build a new batch.');
  assert.equal(sha(path.join(input[1], 'YLMCL.exe')), prior.components['ylmcl-gpui.exe'].sha256);
}
const hotfix = clientFix ? (prior.hotfix ?? 0) + 1 : 0;
assert(Number.isSafeInteger(hotfix) && hotfix >= Number(clientFix));
const edition = hotfix ? release + '-HF' + hotfix : release;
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
const playerDir = path.join(stage, '玩家版');
const operatorDir = path.join(stage, '服主版');
const playerExe = path.join(playerDir, 'YLMCL.exe');
const operatorExe = path.join(operatorDir, 'YLMCL.exe');
const operatorZip = path.join(operatorDir, 'YLMCL-Server-' + product + '.zip');
const supervisor = clientFix ? path.join(stage, 'ylmcl-session-supervisor.exe') : binary('ylmcl-session-supervisor');
const launcher = binary('ylmcl-gpui');
const manager = binary('ylmcl-server-suite');

const scratch = [scratchPair, suite, clientFix ? supervisor : bridge];

function prepareBatch() {
  if (clientFix) {
    if (prior.layout === 'split-v1') {
      // The trusted local build receipt identifies the embedded generation.
      const bytes = fs.readFileSync(path.join(input[1], 'YLMCL.exe'));
      const offset = prior.embeddedSupervisorOffset;
      const size = prior.components[path.basename(supervisor)].size;
      assert(Number.isSafeInteger(offset) && offset > 0 && Number.isSafeInteger(size) &&
        size > 0 && offset + size <= bytes.length);
      fs.writeFileSync(supervisor, bytes.subarray(offset, offset + size), {flag: 'wx'});
    } else {
      fs.copyFileSync(path.join(input[1], 'runtime', path.basename(supervisor)), supervisor, fs.constants.COPYFILE_EXCL);
    }
    // The first 1.0 package already used the public name. Older batches
    // used the compatibility version. The signed bytes must still match.
    const from = prior.layout === 'split-v1' ? input[1] : path.join(input[1], '开服');
    const names = fs.readdirSync(from).filter(n =>
      [product, prior.product, release].filter(Boolean).some(v => n === 'YLMCL-Server-' + v + '.zip'));
    assert.equal(names.length, 1, 'Expected one matching server suite');
    fs.copyFileSync(path.join(from, names[0]), suite, fs.constants.COPYFILE_EXCL);
    assert.equal(sha(supervisor), prior.components[path.basename(supervisor)].sha256);
    assert.equal(sha(suite), prior.suiteSha256);
    return createPublicKey({format:'jwk', key:{kty:'OKP', crv:'Ed25519',
      x:Buffer.from(prior.suitePublicKey, 'hex').toString('base64url')}});
  }
  node('scripts/build-permission-bridge.mjs', ...input, bridge);
  cargo('-p', 'ylmcl-session', '-p', 'ylmcl-server-suite');
  const { privateKey, publicKey } = generateKeyPairSync('ed25519');
  const publicHex = Buffer.from(publicKey.export({format:'jwk'}).x, 'base64url').toString('hex');
  // packServerSuite verifies that the private key corresponds to the host key.
  packServerSuite(manager, privateKey, suite, bridge, publicHex, '0.0.0');
  return publicKey;
}

try {
  const publicKey = prepareBatch();
  const publicHex = Buffer.from(publicKey.export({format:'jwk'}).x, 'base64url').toString('hex');
  env.YLMCL_SUITE_PUBLIC_KEY = publicHex;
  env.YLMCL_BETA_SUPERVISOR_SHA256 = sha(supervisor);
  env.YLMCL_BETA_SUPERVISOR_PATH = supervisor;
  cargo('--manifest-path', 'desktop-gpui/Cargo.toml', '--bin', 'ylmcl-gpui');
  assert.equal(sha(supervisor), env.YLMCL_BETA_SUPERVISOR_SHA256);
  const receipt = JSON.parse(run(python, ['scripts/release/beta_bundle.py',
    'pack', edition, revision, launcher, supervisor, suite, scratchPair], true));
  const [pair, sidecar] = JSON.parse(run(python, ['scripts/release/inspect.py', scratchPair, suite], true));
  assert.equal(pair.min_suite, '0.0.0');
  assert.equal(sidecar.version, release);
  assert(verify(null, Buffer.from(sidecar.payload, 'base64'), publicKey, Buffer.from(sidecar.signature, 'hex')));
  for (const file of [manager, bridge]) {
    const name = path.basename(file);
    const expected = prior ? prior.components[name].sha256 : sha(file);
    assert.equal(sidecar.inventory[name].sha256, expected);
  }
  if (prior) assert.equal(sidecar.sha256, prior.suiteSha256);
  assert.equal(pair.inventory['ylmcl-gpui.exe'].sha256, sha(launcher));
  assert.equal(pair.inventory['ylmcl-session-supervisor.exe'].sha256, sha(supervisor));
  assert.equal(receipt.sha256, sha(launcher));
  fs.mkdirSync(playerDir);
  fs.mkdirSync(operatorDir);
  for (const file of [playerExe, operatorExe]) {
    fs.copyFileSync(launcher, file, fs.constants.COPYFILE_EXCL);
    assert.equal(sha(file), receipt.sha256);
  }
  fs.copyFileSync(suite, operatorZip, fs.constants.COPYFILE_EXCL);
  assert.equal(sha(operatorZip), sidecar.sha256);
  assert.deepEqual(fs.readdirSync(playerDir), ['YLMCL.exe']);
  assert.deepEqual(fs.readdirSync(operatorDir).sort(), [path.basename(operatorZip), 'YLMCL.exe'].sort());
  checkSource();
  const proof = {product, version:release, revision, windowsSigned:false, onlineUpdates:false,
    ...(prior && {hotfix, previousRevision:prior.revision}),
    suitePublicKey:publicHex, suiteSha256:sidecar.sha256, components:{...pair.inventory, ...sidecar.inventory},
    ...receipt};
  fs.writeFileSync(path.join(stage, 'build.json'), JSON.stringify(proof, null, 2) + '\n', {flag:'wx'});
  fs.writeFileSync(path.join(stage, 'SHA256SUMS.txt'), [playerExe, operatorExe, operatorZip]
    .map(file => sha(file) + '  ' + path.relative(stage, file).replaceAll('\\','/') + '\r\n').join(''), {flag:'wx'});
  for (const f of scratch) fs.unlinkSync(f);
  assert(!fs.existsSync(output));
  fs.renameSync(stage, output);
  console.log('Player EXE and operator EXE + signed suite', output, receipt.sha256);
} finally {
  // Do not recursively remove an unexpected file or a pre-existing directory.
  if (fs.existsSync(stage) && path.dirname(stage) === parent && fs.realpathSync(stage) === stage) {
    for (const file of [...scratch, playerExe, operatorExe, operatorZip, path.join(stage, 'build.json'), path.join(stage,'SHA256SUMS.txt')]) {
      if (fs.existsSync(file) && fs.lstatSync(file).isFile()) fs.unlinkSync(file);
    }
    for (const dir of [playerDir, operatorDir]) if (fs.existsSync(dir)) fs.rmdirSync(dir);
    fs.rmdirSync(stage);
  }
}
