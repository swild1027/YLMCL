import {test} from 'node:test';
import assert from 'node:assert/strict';
import {receiver} from './feedback-receiver.mjs';
test('only bounded diagnostics are accepted and duplicate reports are merged',async()=>{
  const server=receiver(':memory:');
  await new Promise(ok=>server.listen(0,'127.0.0.1',ok));
  const base='http://127.0.0.1:'+server.address().port;
  const send=async data=>fetch(base+'/v1',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(data)});
  const read=async()=> (await fetch(base+'/summary')).json();
  try{
    for(const bad of [[1,8,2,1,65],[1,8,2,9,15],['path',2,3,4,5],{name:'login'},[1,8,2,1,15,12]])assert.equal((await send(bad)).status,422);
    assert.deepEqual(await (await send([0,19,0,0,0])).json(),{ok:true,probe:true});
    assert.equal((await read()).rows.length,0);
    for(let n=0;n<3;n++)assert.deepEqual(await (await send([1,8,2,1,15])).json(),{ok:true});
    const {rows}=await read();
    assert.equal(rows.length,1);
    assert.equal(rows[0].amount,15);
    assert.equal(rows[0].windows,1);
  }finally{server.close();}
});
