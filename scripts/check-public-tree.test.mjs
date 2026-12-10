import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { problem } from './check-public-tree.mjs';

test('local runtime data and unrelated binary archives cannot enter the public tree', () => {
  for (const name of ['frontend/.env.prod', 'world/playerdata/private.dat',
    'nested/target/build.exe', 'fixtures/not-reviewed.mrpack', 'build.pfx']) {
    assert.ok(problem(name, '100644', 12), name);
  }
  assert.ok(problem('huge.txt', '100644', 50 * 1024 ** 2 + 1));
  assert.ok(problem('submodule', '160000', 0));
});

test('source, configuration examples and reviewed fixture paths remain usable', () => {
  for (const name of ['crates/ylmcl-storage/src/lib.rs', 'frontend/.env.example',
    'fixtures/gpui-pack-maintenance/original.mrpack', 'server-adapters/jvm/YLMCL-Capture.jar']) {
    assert.equal(problem(name, '100644', 12), null, name);
  }
});
