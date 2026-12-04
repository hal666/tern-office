import http from 'node:http';
import { randomBytes } from 'node:crypto';
import { demand, object, safeId } from './host-scope.mjs';
import { originUrl, viewerRoute, websocketTarget, proxyHttp, proxyUpgrade } from './host-proxy.mjs';

const secret = () => randomBytes(32).toString('base64url');
const viewerBase = '/univer-viewer/';
function json(res, status, data) {
  res.writeHead(status, {'content-type':'application/json; charset=utf-8'});
  res.end(JSON.stringify(data));
}
async function body(req) {
  if (req.headers['content-type']?.split(';')[0].trim() !== 'application/json') return null;
  const chunks = []; let size = 0;
  for await (const chunk of req) { size += chunk.length; if (size > 8192) return null; chunks.push(chunk); }
  try { return JSON.parse(Buffer.concat(chunks).toString('utf8')); } catch { return null; }
}
function browserState(state, origin, sessionId, key) {
  // Rebuild every address; neither gateway origin/credentials nor arbitrary URLs in DB fields
  // are data for the browser. The session id here identifies a scope; it is NOT a bearer token.
  const scopedUrl = value => {
    const url = originUrl(value, origin);
    if (url?.pathname !== viewerBase || url.searchParams.get('file') !== key) return null;
    url.searchParams.set('sessionId', sessionId);
    return url.pathname + url.search;
  };
  const map = ({openUrl,worktreeUrl,mergeUrl,...value}) => ({...value,
    ...(openUrl && {openUrl:scopedUrl(openUrl)}), ...(worktreeUrl && {worktreeUrl:scopedUrl(worktreeUrl)}), ...(mergeUrl && {mergeUrl:scopedUrl(mergeUrl)})});
  return {...state, gateway:origin, viewerUrl:scopedUrl(state.viewerUrl), worktrees:state.worktrees.map(w => ({...map(w), units:w.units.map(map)}))};
}
export async function startViewer(service, {workspace, file, worktreeId, unitId}, {onClose} = {}) {
  const ready = await service.ensureGateway();
  demand(ready.ok, ready.reason || 'Gateway startup failed.', 'GATEWAY_UNAVAILABLE');
  const gateway = ready.gateway;
  demand(/^http:\/\/127\.0\.0\.1:[1-9][0-9]{0,4}$/.test(gateway) && new URL(gateway).origin === gateway, 'Provider returned a non-loopback gateway.', 'UNSAFE_GATEWAY');
  const headers = service.gatewayHeaders;
  demand(object(headers) && Object.entries(headers).some(([k,v]) => k.toLowerCase() === 'authorization' && typeof v === 'string' && v.length > 0), 'Private gateway authentication is not configured.', 'UNSAFE_GATEWAY');
  const scope = {workspace,file};
  await service.fileState(scope); // opens the real current-format file; surface SDK failures before returning a launch URL
  const host = `${randomBytes(16).toString('hex')}.localhost`;
  const key = Buffer.from(file).toString('base64url');
  const sessionId = randomBytes(16).toString('hex');
  let launch = '/launch/' + secret();
  const cookie = `tern_office=${secret()}`;
  const doc = new URLSearchParams({file:key, sessionId});
  if (worktreeId !== undefined) { demand(safeId(worktreeId), 'Invalid worktreeId.'); doc.set('worktree', worktreeId); }
  if (unitId !== undefined) { demand(safeId(unitId), 'Invalid unitId.'); doc.set('unit', unitId); }
  let origin, authority, idle, lifetime, closing;
  const server = http.createServer({headersTimeout:15000, requestTimeout:120000, maxHeaderSize:16384}, (req, res) => {
    res.setHeader('referrer-policy','no-referrer');
    res.setHeader('cache-control','no-store');
    res.setHeader('x-content-type-options','nosniff');
    res.setHeader('x-frame-options','DENY');
    res.setHeader('cross-origin-resource-policy','same-origin');
    res.setHeader('content-security-policy', "frame-ancestors 'none'; base-uri 'none'; object-src 'none'");
    const reject = (status = 403) => { res.writeHead(status); res.end(); };
    void (async () => {
      const url = incoming(req);
      if (!url) return reject();
      if (launch && url.pathname === launch && !url.search && req.method === 'GET') {
        if (req.headers['sec-fetch-dest'] && req.headers['sec-fetch-dest'] !== 'document') return reject();
        launch = null;
        touch();
        res.writeHead(303, {'set-cookie':cookie + '; HttpOnly; SameSite=Strict; Path=/',location:viewerBase + '?' + doc}); res.end(); return;
      }
      if (!authorized(req)) return reject();
      if (url.pathname === viewerBase + 'runtime-config' && req.method === 'GET') {
        touch(); return json(res, 200, {desktopStreamBaseUrl:origin});
      }
      if (url.pathname === '/univer-api/status' && req.method === 'GET') {
        touch(); const [{phase,owned}, unitContent] = await Promise.all([service.gatewayStatus(),service.unitContentStatus()]);
        return json(res, 200, {gateway:{phase,owned,gateway:phase === 'running' ? origin : null},unitContent});
      }
      const matches = (f,s) => (f === file || f === key) && s === sessionId;
      if (url.pathname === '/univer-api/state' && req.method === 'GET') {
        if (!matches(url.searchParams.get('file'),url.searchParams.get('sessionId'))) return reject();
        touch(); return json(res, 200, browserState(await service.fileState(scope),origin,sessionId,key));
      }
      if (url.pathname === '/univer-api/worktree-action' && req.method === 'POST') {
        const input = await body(req);
        if (!object(input) || !matches(input.file,input.sessionId) || !safeId(input.worktreeId) || !['ready','reopen','merge','discard'].includes(input.action)) return reject();
        touch(); const result = await service.worktreeAction({...scope,action:input.action,worktreeId:input.worktreeId});
        return json(res, 200, {ok:result.ok, ...(result.ok ? {action:input.action,worktreeId:input.worktreeId} : {reason:'Gateway rejected the review action.'}), ...(result.state && {state:browserState(result.state,origin,sessionId,key)})});
      }
      const route = viewerRoute(url,key,req.method);
      if (!route) return reject(404);
      if (route.document && url.searchParams.get('sessionId') !== sessionId) return reject();
      if (route.fileApi && ['script','style','worker','serviceworker','sharedworker','iframe','object','embed'].includes(req.headers['sec-fetch-dest'])) return reject();
      if (route.document) res.setHeader('content-security-policy', `default-src 'self'; connect-src 'self' ws://${authority}; script-src ${origin}/univer-viewer/ 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; font-src 'self' data:; img-src 'self' blob: data:; media-src 'self' blob: data:; worker-src 'self' blob:; object-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'`);
      touch(); proxyHttp(req,res,route,gateway,headers);
    })().catch(() => { if (!res.headersSent) json(res,502,{ok:false,error:'Viewer operation failed.'}); else res.destroy(); });
  });
  function incoming(req) {
    if (req.socket.remoteAddress !== '127.0.0.1' || !origin || req.headers.host !== authority) return null;
    if (req.headers.origin !== undefined && req.headers.origin !== origin) return null;
    return originUrl(req.url,origin);
  }
  function authorized(req) {
    if (launch || !req.headers.cookie?.split(/;\s*/).includes(cookie)) return false;
    const site = req.headers['sec-fetch-site'];
    if (site !== undefined && site !== 'none' && site !== 'same-origin') return false;
    return (req.method === 'GET' || req.method === 'HEAD') || req.headers.origin === origin;
  }
  server.on('upgrade', (req,socket,head) => {
    const url = incoming(req);
    const path = url && authorized(req) && req.method === 'GET' && req.headers.origin === origin && websocketTarget(url,key,origin);
    if (!path) { socket.end('HTTP/1.1 403 Forbidden\r\nConnection: close\r\n\r\n'); return; }
    touch(); proxyUpgrade(req,socket,head,path,gateway,headers,touch);
  });
  const peers = new Set();
  server.maxConnections = 128;
  server.on('connection', socket => { peers.add(socket); socket.once('close', () => peers.delete(socket)); });
  function close() {
    if (!closing) closing = (async () => {
      clearTimeout(idle); clearTimeout(lifetime);
      const stopped = new Promise(resolve => server.close(resolve));
      for (const socket of peers) socket.destroy();
      try { await stopped; } finally { onClose?.(); }
    })();
    return closing;
  }
  function touch() { if (!closing) { clearTimeout(idle); idle = setTimeout(() => { void close(); }, 30 * 60_000); } }
  await new Promise((resolve,reject) => { server.once('error',reject); server.listen(0,'127.0.0.1',() => { server.off('error',reject); resolve(); }); });
  authority = `${host}:${server.address().port}`;
  origin = 'http://' + authority;
  idle = setTimeout(() => { void close(); }, 120_000); // unclaimed launch URL expires first
  lifetime = setTimeout(() => { void close(); }, 8 * 60 * 60_000);
  return {url:origin + launch, close};
}
