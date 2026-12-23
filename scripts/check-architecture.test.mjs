import { test } from 'node:test';
import assert from 'node:assert/strict';
import path from 'node:path';
import { architectureErrors, productFeatureErrors } from './check-architecture.mjs';

const dir = role => path.resolve('fixture', role);
const pkg = (role, ...dependencies) => ({ name: 'ylmcl-' + role,
  manifest_path: path.join(dir(role), 'Cargo.toml'), dependencies });
const dep = (role, kind = null, rename = null) => ({ name: 'ylmcl-' + role,
  path: dir(role), kind, rename });
const check = (...packages) => architectureErrors(packages, value => value);

test('the CLI and GPUI share the application owner without a reverse edge', () => {
  assert.deepEqual(check(pkg('app', dep('orchestrator')), pkg('orchestrator', dep('storage')),
    pkg('storage'), pkg('cli', dep('app'), dep('storage','dev')), pkg('gpui', dep('app')),
    pkg('desktop-host', dep('app'))), []);
});

test('a retired desktop package has no implicit access to the player backend', () => {
  assert.match(check(pkg('desktop', dep('app')), pkg('app'))[0], /classify the new Cargo package/);
});

test('release checks catch test-only features on the resolved dependency graph', () => {
  assert.deepEqual(productFeatureErrors('ylmcl-gpui v0.3.0 (workspace)|\ngpui-kit v0.12.0|default,assets'), []);
  const errors = productFeatureErrors([
    'ylmcl-storage v0.1.0|fault-lab (*)', 'ylmcl-app v0.1.0 (workspace)|pack-fixture',
    'ylmcl-gpui v0.3.0|headless-ui,ui-replay', 'gpui-pre v0.3.15|default,test-support',
  ].join('\n'));
  assert.equal(errors.length, 5);
  assert.throws(() => productFeatureErrors('invalid'), /format/);
});

test('detects opposite layers even behind a Cargo alias or target predicate', () => {
  assert.deepEqual(check(pkg('app'), pkg('core', { ...dep('app', null, 'internal'), target: 'cfg(windows)' })),
    ['ylmcl-core -> ylmcl-app (normal): dependency crosses the Cargo layer boundary']);
});

test('test-only edge does not permit production or build-script use', () => {
  assert.equal(check(pkg('storage'), pkg('cli', dep('storage'), dep('storage', 'build'))).length, 2);
  assert.deepEqual(check(pkg('storage'), pkg('cli', dep('storage', 'dev'))), []);
});

test('flags a dependency outside the known graph or a registry substitution of a local package', () => {
  assert.equal(check(pkg('core', dep('storage'), { ...dep('app'), path: null })).length, 2);
  assert.match(check(pkg('new-component'))[0], /classify the new Cargo package/);
});

test('the session supervisor stays a leaf even when the launcher uses it', () => {
  assert.deepEqual(check(pkg('session'), pkg('app', dep('session')), pkg('gpui', dep('session'))), []);
  assert.deepEqual(check(pkg('session', dep('gpui')), pkg('gpui')),
    ['ylmcl-session -> ylmcl-gpui (normal): dependency crosses the Cargo layer boundary']);
});
