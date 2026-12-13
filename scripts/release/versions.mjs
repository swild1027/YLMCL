import assert from 'node:assert/strict';

// Same SemVer subset as the release spec. Never compare 1.10 and 1.9 as strings.
function parse(value) {
  assert.equal(typeof value, 'string');
  const match = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?$/.exec(value);
  assert.ok(match, 'Invalid release version: ' + value);
  const core = match.slice(1,4).map(BigInt);
  assert.ok(core.every(n => n <= 0xffffffffffffffffn), 'Version exceeds u64');
  const pre = match[4]?.split('.').map(id => {
    if (!/^\d+$/.test(id)) return id;
    assert.ok(id === '0' || !id.startsWith('0'), 'Invalid prerelease number');
    return BigInt(id);
  });
  return {core, pre};
}

function satisfies(actual, floor) {
  const a = parse(actual), b = parse(floor);
  for (let i=0; i<3; ++i) {
    if (a.core[i] !== b.core[i]) return a.core[i] > b.core[i];
  }
  if (!a.pre || !b.pre) return !a.pre;
  for (let i=0; i<Math.min(a.pre.length,b.pre.length); ++i) {
    const x = a.pre[i], y = b.pre[i];
    if (typeof x !== typeof y) return typeof x === 'string';
    if (x !== y) return x > y;
  }
  return a.pre.length >= b.pre.length;
}

export function validateVersions(spec, signedSuite) {
  parse(spec.product);
  assert.ok(satisfies(spec.launcher.version, spec.min_launcher), 'Launcher is below min_launcher');
  assert.ok(satisfies(spec.suite.version, spec.min_suite), 'Suite is below min_suite');
  if (signedSuite && Object.hasOwn(signedSuite,'min_launcher')) {
    assert.equal(signedSuite.min_launcher, spec.min_launcher, 'Signed suite min_launcher differs');
  }
}
