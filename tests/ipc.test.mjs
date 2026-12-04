import { test } from 'node:test';
import assert from 'node:assert/strict';
import net from 'node:net';
import { randomUUID } from 'node:crypto';
import { rpc, serveRpc } from '../runtime/host-ipc.mjs';
const stopped = server => new Promise(resolve => server.close(resolve));

test('private owner authenticates itself before receiving the tool body', async t => {
  const ep = {key:randomUUID(),pipe:'\\\\.\\pipe\\tern-test-'+randomUUID()};
  let count = 0;
  const srv = net.createServer(socket => { void serveRpc(socket,ep,async req=>{count++;return {ok:true,value:req.value};}); });
  await new Promise((res,rej)=>{srv.once('error',rej);srv.listen(ep.pipe,res);});t.after(()=>stopped(srv));
  await assert.rejects(rpc({...ep,key:'wrong-test-key'},{value:123}),{code:'IPC_AUTH_FAILED'});assert.equal(count,0);
  assert.deepEqual(await rpc(ep,{value:456}),{ok:true,value:456}); assert.equal(count,1);
});
