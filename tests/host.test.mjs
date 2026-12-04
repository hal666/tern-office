import { test } from 'node:test';
import assert from 'node:assert/strict';
import http from 'node:http';
import net from 'node:net';
import path from 'node:path';
import os from 'node:os';
import { execFile } from 'node:child_process';
import { mkdtemp, rm, mkdir, writeFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { createHash, randomUUID } from 'node:crypto';
import { startViewer } from '../runtime/host-viewer.mjs';
import { originUrl, websocketTarget } from '../runtime/host-proxy.mjs';
import { rpc, serveRpc } from '../runtime/host-ipc.mjs';

const cli = fileURLToPath(new URL('../runtime/cli.mjs',import.meta.url));
const listen = server => new Promise((resolve,reject) => { server.once('error',reject); server.listen(0,'127.0.0.1',resolve); });
const stopped = server => new Promise(resolve => server.close(resolve));
function command(req, engineDir) {
  return new Promise((resolve,reject) => {
    const child = execFile(process.execPath,[cli],{timeout:8000,env:{...process.env,TERN_OFFICE_ENGINE_DIR:engineDir}},(error,out) => {
      try { const value = JSON.parse(out); assert.equal(error?.code ?? 0, value.ok ? 0 : 1); resolve(value); } catch (e) { reject(e); }
    }); child.stdin.end(typeof req === 'string' ? req : JSON.stringify(req));
  });
}
test('CLI creates/inspects/copies a real container without an engine; fail closed for out-of-scope writes and missing engine', async t => {
  const root = await mkdtemp(path.join(os.tmpdir(),'tern-cli-')); t.after(() => rm(root,{recursive:true,force:true}));
  const workspace = path.join(root,'work'); await mkdir(workspace);
  const run = req => command({...{workspace,file:'report.univer',dataDir:path.join(root,'data')},...req},path.join(root,'no-engine'));
  assert.equal((await run({op:'new'})).version,3);
  const metadata = await run({op:'status'}); assert.equal(metadata.ok,true); assert.deepEqual(metadata.units,[]);
  assert.equal((await run({op:'tool',tool:'univer_status',args:{}})).file,metadata.file);
  assert.equal((await run({op:'copy',output:'copy.univer'})).file,path.join(workspace,'copy.univer'));
  assert.equal((await run({op:'copy',output:'../steal.univer'})).ok,false);
  assert.equal((await run({op:'open'})).code,'ENGINE_NOT_INSTALLED');
  assert.equal((await run({op:'engine-status'})).available,false);
  assert.equal((await run({op:'tool',tool:'univer_worktree',args:{action:'merge',worktreeId:'x'}})).code,'HUMAN_REVIEW_REQUIRED');
  assert.equal((await run({op:'tool',tool:'univer_import',args:{name:'a',source:cli,worktreeId:'x'}})).code,'SCOPE_DENIED');
  assert.equal((await run({op:'tool',tool:'unit',args:{action:'create',kind:'doc',name:'a',worktreeId:'x',workspace:{policy:'all'}}})).code,'INVALID_REQUEST');
  await writeFile(path.join(workspace,'bad.univer'),'Not an SQLite database');
  assert.equal((await run({op:'open',file:'bad.univer'})).code,'UNSUPPORTED_SCHEMA');
  assert.equal((await command('not JSON',root)).code,'INVALID_JSON');
});

// This fixture exercises real HTTP/WebSocket authentication and forwarding ONLY; it is not
// an engine implementation or a test of workbook operations, rendering, or SDK licensing.
test('Viewer authenticates its one-time launch, binds Host, Origin and exact file; strips credentials both ways', async t => {
  let observed, upgraded;
  const probe = http.createServer((req,res) => {
    observed = {headers:req.headers,url:req.url};
    res.writeHead(200,{'content-type':'text/plain','set-cookie':'private=gateway','x-private-data':'hide','access-control-allow-origin':'*'}); res.end('probe');
  });
  probe.on('upgrade',(req,socket) => {
    upgraded = {headers:req.headers,url:req.url};
    const accept = createHash('sha1').update(req.headers['sec-websocket-key']+'258EAFA5-E914-47DA-95CA-C5AB0DC85B11').digest('base64');
    socket.end(`HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Accept: ${accept}\r\n\r\n`);
  });
  await listen(probe);
  const gateway = `http://127.0.0.1:${probe.address().port}`;
  const file = path.join(os.tmpdir(),'scoped.univer');
  const fixture = {gatewayHeaders:{Authorization:'Bearer transport-test-only'},ensureGateway:async()=>({ok:true,gateway}),fileState:async()=>({ok:true,file,gateway,viewerUrl:null,worktrees:[]})};
  const viewer = await startViewer(fixture,{workspace:os.tmpdir(),file});
  t.after(async()=>{ await viewer.close(); await stopped(probe); });
  const url = new URL(viewer.url);
  const request = (p,headers={},method='GET') => new Promise((resolve,reject) => {
    const req = http.request({hostname:'127.0.0.1',port:url.port,path:p,method,headers:{host:url.host,...headers}},res => {
      res.resume();res.on('end',()=>resolve({status:res.statusCode,headers:res.headers}));
    }); req.once('error',reject);req.end();
  });
  assert.equal((await request(url.pathname,{host:'hostile.example'})).status,403);
  const launch = await request(url.pathname); assert.equal(launch.status,303);
  assert.match(launch.headers['set-cookie'][0],/HttpOnly; SameSite=Strict/);
  assert.equal((await request(url.pathname)).status,403);
  const cookie = launch.headers['set-cookie'][0].split(';')[0];
  assert.equal((await request(launch.headers.location)).status,403);
  assert.equal((await request(launch.headers.location,{cookie})).status,200);
  assert.equal(observed.url,'/univer-viewer/');
  const key = Buffer.from(file).toString('base64url'); const base = '/uf/' + key;
  const browser = {cookie,origin:url.origin,authorization:'Browser secret',referer:viewer.url,'x-forwarded-host':'untrusted'};
  const exact = await request(base + '/units',browser);assert.equal(exact.status,200);
  assert.equal(observed.url,base+'/units');assert.equal(observed.headers.authorization,fixture.gatewayHeaders.Authorization);
  for (const k of ['cookie','referer','origin','x-forwarded-host']) assert.equal(observed.headers[k],undefined);
  for (const k of ['set-cookie','access-control-allow-origin','x-private-data']) assert.equal(exact.headers[k],undefined);
  for (const p of ['/uf/another/units',base+'/../another/units','/univer-viewer/uf/another/units',base+'/execute',base+'/universer-api/worktrees/admin','/univer-api/gateway/start']) assert.ok((await request(p,browser)).status >= 400);
  assert.equal((await request(base + '/units',{...browser,origin:'https://elsewhere.example'})).status,403);
  assert.equal((await request(base + '/units',{cookie,'sec-fetch-site':'cross-site'})).status,403);
  assert.equal((await request(base + '/worktrees/x/discard',{cookie},'POST')).status,403);
  assert.equal((await request(base,browser,'POST')).status,404);
  assert.equal((await request('/univer-api/state?file=a&sessionId=elsewhere',browser)).status,403);
  const tunnel = '/univer-viewer/ws?target='+encodeURIComponent(base+'/universer-api/comb/connect')+'&sessionTicket=ticket';
  const upgrade = (p,origin) => new Promise((resolve,reject) => {
    const req = http.request({hostname:'127.0.0.1',port:url.port,path:p,headers:{...browser,host:url.host,origin,connection:'Upgrade',upgrade:'websocket','sec-websocket-version':'13','sec-websocket-key':'dGhlIHNhbXBsZSBub25jZQ=='}},res=>{res.resume();resolve(res.statusCode);});
    req.on('error',reject); req.on('upgrade',(res,s)=>{s.destroy();resolve(res.statusCode);});req.end();
  });
  assert.equal(await upgrade(tunnel,'http://attacker.example'),403);
  assert.equal(await upgrade('/univer-viewer/ws?target=/uf/other/events',url.origin),403);
  assert.equal(await upgrade(tunnel,url.origin),101);
  assert.equal(upgraded.url,base+'/universer-api/comb/connect?sessionTicket=ticket');
  assert.equal(upgraded.headers.authorization,fixture.gatewayHeaders.Authorization);assert.equal(upgraded.headers.cookie,undefined);
  assert.equal(await upgrade(base+'/worktrees/draft/events',url.origin),101);
  assert.equal(upgraded.url,base+'/worktrees/draft/events');
  assert.equal(await upgrade('/uf/other/events',url.origin),403);
  for (const p of ['//other.example/path','/%2e%2e/x','/a%2fb','/x%252fy']) assert.equal(originUrl(p,url.origin),null);
  assert.equal(websocketTarget(new URL('/univer-viewer/ws?target='+encodeURIComponent(base+'/events')+'&admin=true',url), key,url.origin),null);
});

test('private owner authenticates itself before receiving the tool body', async t => {
  const name = randomUUID(); const ep = {key:randomUUID(),pipe:process.platform === 'win32' ? '\\\\.\\pipe\\tern-test-'+name : path.join(os.tmpdir(),name)};
  let count = 0;
  const srv = net.createServer(socket => { void serveRpc(socket,ep,async req=>{count++;return {ok:true,value:req.value};}); });
  await new Promise((res,rej)=>{srv.once('error',rej);srv.listen(ep.pipe,res);});t.after(()=>stopped(srv));
  await assert.rejects(rpc({...ep,key:'wrong-test-key'},{value:123}),{code:'IPC_AUTH_FAILED'});assert.equal(count,0);
  assert.deepEqual(await rpc(ep,{value:456}),{ok:true,value:456}); assert.equal(count,1);
});
