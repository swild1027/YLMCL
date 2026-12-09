import { test } from 'node:test';
import assert from 'node:assert/strict';
import path from 'node:path';
import { architectureErrors } from './check-architecture.mjs';

const dir = role => path.resolve('fixture', role);
const pkg = (role, ...dependencies) => ({ name: 'ylmcl-' + role,
  manifest_path: path.join(dir(role), 'Cargo.toml'), dependencies });
const dep = (role, kind = null, rename = null) => ({ name: 'ylmcl-' + role,
  path: dir(role), kind, rename });
const check = (...packages) => architectureErrors(packages, value => value);

test('shared owner is reached from both shells without a reverse edge', () => {
  assert.deepEqual(check(pkg('app', dep('orchestrator')), pkg('orchestrator', dep('storage')),
    pkg('storage'), pkg('desktop', dep('app')), pkg('gpui', dep('app')),
    pkg('cli', dep('storage', 'dev'))), []);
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
