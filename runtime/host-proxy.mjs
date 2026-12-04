import http from 'node:http';
import { safeId } from './host-scope.mjs';

// Use origin-form paths only. Do not let either WHATWG URL normalization or the Gateway's
// empty-segment filtering turn a rejected URL into another route after authorization.
export function originUrl(raw, origin) {
  if (typeof raw !== 'string' || !raw.startsWith('/') || /[\x00-\x20\x7f#\\]/.test(raw)) return null;
  const path = raw.split('?', 1)[0];
  if (path.includes('//') || /%(?:2f|5c|00|25)/i.test(path)) return null;
  try {
    if (path.split('/').some(part => ['.','..'].includes(decodeURIComponent(part)))) return null;
    const url = new URL(raw, origin);
    return url.origin === origin && url.pathname === path ? url : null;
  } catch { return null; }
}
const id = '[A-Za-z0-9_~-][A-Za-z0-9_.~-]{0,255}';
const comparison = new RegExp(`^/comparisons/${id}/units/${id}(?:/diff)?$`);
const preview = new RegExp(`^/preview(?:/units/${id})?$`);
const socketPath = new RegExp(`^(?:/worktrees/${id})?/(?:events|universer-api/comb/connect)$`);
const assets = /^\/univer-viewer\/assets\/(?:[A-Za-z0-9_~+@.-]+\/)*[A-Za-z0-9_~+@.-]+$/;
const action = /^\/(merge|discard|ready|reopen)$/;
export function viewerRoute(url, key, method) {
  const p = url.pathname;
  if (p === '/univer-viewer/' || p === '/univer-viewer') {
    if (method !== 'GET' || url.searchParams.getAll('file').length !== 1 || url.searchParams.get('file') !== key) return null;
    return {path:'/univer-viewer/', document:true}; // NEVER forward Viewer URL/search to Gateway
  }
  if (p === '/univer-viewer/tern-license.js' || assets.test(p)) return method === 'GET' || method === 'HEAD' ? {path:p} : null;
  const base = `/uf/${key}`;
  if (!p.startsWith(base + '/') && p !== base) return null;
  if (method !== 'GET' && method !== 'POST') return null;
  let rest = p.slice(base.length);
  const parts = rest.split('/');
  const scoped = parts[1] === 'worktrees' && parts.length >= 3;
  if (scoped) {
    if (!safeId(parts[2])) return null;
    rest = '/' + parts.slice(3).join('/');
  }
  // No file-create, generic control API, CLI/worker actions, administrative endpoints,
  // nor the SDK's internal /universer-api/worktrees/... (which bypasses this scope parser).
  const read = method === 'GET';
  const allowed = (read && (rest === '/units' || (!scoped && ['', '/worktrees'].includes(rest)))) ||
    (scoped && ((read && (preview.test(rest) || comparison.test(rest))) || (!read && (rest === '/comparisons' || action.test(rest))))) ||
    /^\/universer-api\/(?:snapshot|authz|history|comb)(?:\/[A-Za-z0-9_%~.+@-]+)*$/.test(rest) ||
    rest === '/universer-api/user/session-ticket' || (!read && rest === '/universer-api/stream/file/upload') ||
    (read && /^\/universer-api\/file\/[A-Za-z0-9_%~.+@-]+\/(?:sign-url|content)$/.test(rest)) ||
    (!scoped && (read ? /^\/universer-api\/exchange\/task\/[A-Za-z0-9_%~.+@-]+$/ : /^\/universer-api\/exchange\/(?:import|[A-Za-z0-9_-]+\/(?:import|export))$/).test(rest));
  return allowed ? {path:p + url.search, fileApi:true} : null;
}
export function websocketTarget(url, key, origin) {
  const tunnel = url.pathname === '/univer-viewer/ws';
  if (tunnel && url.searchParams.getAll('target').length !== 1) return null;
  const target = tunnel ? originUrl(url.searchParams.get('target'), origin) : url;
  const base = `/uf/${key}`;
  if (!target || !target.pathname.startsWith(base + '/') || !socketPath.test(target.pathname.slice(base.length))) return null;
  if (tunnel) for (const [name, value] of url.searchParams) {
    if (name === 'target') continue;
    if (name !== 'sessionTicket' || target.searchParams.has(name)) return null;
    target.searchParams.set(name, value);
  }
  for (const name of target.searchParams.keys()) if (name !== 'sessionTicket') return null;
  return target.pathname + target.search;
}
function selected(headers, names) {
  const result = {};
  for (const name of names) if (typeof headers[name] === 'string') result[name] = headers[name];
  return result;
}
const requestHeaders = ['accept','content-type','content-length','range'];
const responseHeaders = ['content-type','content-length','content-encoding','content-disposition','content-range','accept-ranges'];
export function proxyHttp(req, res, route, gateway, privateHeaders) {
  const upstream = http.request(gateway + route.path, {method:req.method, headers:{...selected(req.headers, requestHeaders), ...privateHeaders}, agent:false});
  const abort = () => upstream.destroy();
  res.once('close', abort);
  req.on('error', abort);
  upstream.on('error', () => { if (res.headersSent) res.destroy(); else { res.writeHead(502); res.end(); } });
  upstream.on('response', reply => {
    const status = reply.statusCode;
    if (status >= 300 && status < 400) { reply.destroy(); res.writeHead(502); res.end(); return; }
    const headers = selected(reply.headers, responseHeaders);
    if (route.fileApi) headers['content-security-policy'] = "sandbox; default-src 'none'";
    res.writeHead(status, headers);
    reply.on('error', () => res.destroy());
    reply.pipe(res);
  });
  req.pipe(upstream);
}
// Bridge the actual RFC6455 handshake and byte streams with backpressure, retaining frame
// opcodes/masking, but regenerating Host and projecting just the handshake headers each way.
export function proxyUpgrade(req, socket, head, path, gateway, privateHeaders, touch) {
  const hs = selected(req.headers, ['sec-websocket-key','sec-websocket-version','sec-websocket-protocol']);
  if (hs['sec-websocket-version'] !== '13' || !/^[A-Za-z0-9+/]{22}==$/.test(hs['sec-websocket-key'] ?? '') || req.headers.upgrade?.toLowerCase() !== 'websocket') { socket.destroy(); return; }
  const upstream = http.request(gateway + path, {headers:{...hs, ...privateHeaders, upgrade:'websocket', connection:'Upgrade'}, agent:false});
  const abort = () => upstream.destroy();
  socket.once('close', abort); socket.once('error', abort);
  upstream.setTimeout(15000, () => upstream.destroy());
  upstream.once('response', res => { res.destroy(); socket.destroy(); });
  upstream.once('error', () => socket.destroy());
  upstream.once('upgrade', (res, peer, initial) => {
    const accept = res.headers['sec-websocket-accept'];
    if (res.statusCode !== 101 || !accept || socket.destroyed) { peer.destroy(); socket.destroy(); return; }
    const headers = selected(res.headers, ['sec-websocket-accept','sec-websocket-protocol']);
    socket.write('HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n' + Object.entries(headers).map(([k,v]) => `${k}: ${v}\r\n`).join('') + '\r\n');
    peer.setTimeout(0);
    peer.on('error', () => socket.destroy()); peer.once('close', () => socket.destroy());
    socket.once('close', () => peer.destroy());
    if (head.length) peer.write(head);
    if (initial.length) socket.write(initial);
    socket.on('data', chunk => { if ((chunk[0] & 15) <= 2) touch(); }); // not idle heartbeat pongs
    socket.pipe(peer).pipe(socket);
  });
  upstream.end();
}
