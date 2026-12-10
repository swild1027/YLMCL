import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { checkRoots } from './check-public-history.mjs';

test('an imported root and an incomplete root set are both rejected', () => {
  const allowed = new Set(['public-client', 'public-suite']);
  assert.ok(checkRoots(['public-suite', 'public-client'], allowed));
  assert.ok(!checkRoots(['public-client'], allowed));
  assert.ok(!checkRoots(['public-suite', 'public-client', 'internal-old-root'], allowed));
  assert.ok(!checkRoots(['public-suite', 'internal-old-root'], allowed));
});
