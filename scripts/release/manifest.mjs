// Prepare a byte-exact signing request or assemble it after offline signing.
// Never accepts a private key. Paths in the input are relative to the spec.
import {readFileSync,writeFileSync} from 'node:fs';
import {resolve,dirname} from 'node:path';
import {fileURLToPath} from 'node:url';
import {execFileSync} from 'node:child_process';
import {verify,createPublicKey} from 'node:crypto';
import assert from 'node:assert/strict';
import {validateVersions} from './versions.mjs';

function key(raw){
  assert.match(raw??'',/^[0-9a-f]{64}$/i);
  return createPublicKey({key:{kty:'OKP',crv:'Ed25519',x:Buffer.from(raw,'hex').toString('base64url')},format:'jwk'});
}
const [command,input,output,signatureFile]=process.argv.slice(2);
assert.ok(input&&output&&['prepare','seal'].includes(command),
  'Usage: node scripts/release/manifest.mjs prepare|seal spec.json new-output [signature.bin]');
const spec=JSON.parse(readFileSync(input));
validateVersions(spec);
const paths=[spec.launcher,spec.suite].map(a=>resolve(dirname(input),a.file));
const [pair,suite]=JSON.parse(execFileSync(process.env.YLMCL_FIXTURE_PYTHON||'python',
  [fileURLToPath(new URL('inspect.py',import.meta.url)),...paths]));
const releaseKey=key(process.env.YLMCL_RELEASE_PUBLIC_KEY);
const suiteKey=key(process.env.YLMCL_SUITE_PUBLIC_KEY);
assert.ok(!releaseKey.equals(suiteKey),'Use separate trust roots');
assert.ok(verify(null,Buffer.from(suite.payload,'base64'),suiteKey,Buffer.from(suite.signature,'hex')),'Invalid suite signature');
assert.equal(suite.version,spec.suite.version);
assert.equal(pair.min_suite,spec.min_suite,'Launcher EXE min_suite differs from release spec');
assert.ok(Number.isSafeInteger(spec.expires)&&spec.expires>Date.now()/1000);
assert.ok(typeof spec.notes==='string' && spec.notes.trim() && [...spec.notes].length<=2000);
validateVersions(spec,JSON.parse(Buffer.from(suite.payload,'base64')));
function asset({version,url},{size,sha256}){
  assert.match(url,/^https:\/\/github\.com\/swild1027\/YLMCL\/releases\/download\/[\w.+-]+\/[\w.+-]+\.zip$/);
  assert.equal(new URL(url).href,url);
  return {version,size,sha256,url};
}
if(spec.feedback!==undefined){
  const target=new URL(spec.feedback);
  assert.ok(target.protocol==='https:' && target.hostname && !target.username && !target.password &&
    !target.search && !target.hash && !target.port && target.pathname.endsWith('/v1') && target.href===spec.feedback);
}
const payload=JSON.stringify({schema:1,product:spec.product,platform:'windows-x64',protocol:1,
  notes:spec.notes,expires:spec.expires,launcher:asset(spec.launcher,pair),suite:asset(spec.suite,suite),
  launcher_sha256:pair.inventory['ylmcl-gpui.exe'].sha256,
  supervisor_sha256:pair.inventory['ylmcl-session-supervisor.exe'].sha256,
  min_launcher:spec.min_launcher,min_suite:spec.min_suite,feedback:spec.feedback});
let result=payload;
if(command==='seal'){
  const signature=readFileSync(signatureFile);
  assert.ok(verify(null,Buffer.from(payload),releaseKey,signature),'Signature must cover the exact reconstructed payload');
  result=JSON.stringify({payload,signature:signature.toString('hex')});
}
writeFileSync(output,result,{flag:'wx'});
console.log(command,output);
