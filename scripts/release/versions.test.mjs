import test from 'node:test';
import assert from 'node:assert/strict';
import {validateVersions} from './versions.mjs';

test('allow independent versions, enforce actual SemVer floors before signing', () => {
  const spec = {product:'4.0.0',launcher:{version:'1.10.0-beta.11'},suite:{version:'0.7.1'},
    min_launcher:'1.9.0',min_suite:'0.1.0'};
  validateVersions(spec, {});
  validateVersions({...spec,min_launcher:'1.10.0-beta.2'});
  validateVersions({...spec,min_launcher:'1.10.0-beta.11',min_suite:'0.7.1'});
  assert.throws(()=>validateVersions(spec,{min_launcher:'1.8.0'}),/differs/);
  for (const min_launcher of ['1.10.0','1.10.0-beta.12','1.10.0-beta.01','2.0.0','18446744073709551616.0.0']) {
    assert.throws(()=>validateVersions({...spec,min_launcher}));
  }
  assert.throws(()=>validateVersions({...spec,min_suite:'0.7.2'}),/min_suite/);
});
