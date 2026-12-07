import http from 'node:http';
import { randomBytes } from 'node:crypto';
import { createReadStream } from 'node:fs';
import { stat } from 'node:fs/promises';
import { pipeline } from 'node:stream/promises';
import path from 'node:path';
import { demand, errorResult, object } from './host-scope.mjs';

const secret = () => randomBytes(32).toString('base64url');
const media = { '.html': 'text/html; charset=utf-8', '.js': 'text/javascript; charset=utf-8', '.css': 'text/css; charset=utf-8', '.woff': 'font/woff', '.woff2': 'font/woff2', '.ttf': 'font/ttf', '.png': 'image/png', '.gif': 'image/gif', '.jpg': 'image/jpeg', '.webp': 'image/webp', '.svg': 'image/svg+xml', '.wasm': 'application/wasm' };
const policy = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'; worker-src 'self' blob:; object-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'";
const idleMs = 30 * 60_000, launchMs = 120_000, maxBody = 96 * 1024 * 1024;
const json = (res, s, d) => { res.writeHead(s, { 'content-type': 'application/json; charset=utf-8' }); res.end(JSON.stringify(d)); };
const reject = (res, s = 403) => { res.writeHead(s); res.end(); };
const guard = (k, v) => { if (k === '__proto__' || k === 'constructor' || k === 'prototype') throw Error(); return v; };
const statusOf = { SOURCE_CHANGED: 409, COPY_ONLY: 409, INVALID_REQUEST: 400, INVALID_SNAPSHOT: 400, TOO_LARGE: 413, BUSY: 429, EXPORT_FAILED: 422, UNSAFE_RESOURCE: 422 };

async function requestData(req) {
  demand(req.headers['content-type']?.split(';')[0].trim() === 'application/json' && !req.headers['content-encoding'], '请发送 JSON 快照。', 'INVALID_REQUEST');
  const check = n => demand(n <= maxBody, '文档快照超过安全上限。', 'TOO_LARGE'); check(Number(req.headers['content-length'] || 0));
  let size = 0; const chunks = []; for await (const p of req) { check(size += p.length); chunks.push(p); }
  const raw = Buffer.concat(chunks, size).toString('utf8');
  let v; try { v = (raw.includes('__proto__') || raw.includes('constructor') || raw.includes('prototype') || raw.includes('\\u')) ? JSON.parse(raw, guard) : JSON.parse(raw); } catch { demand(false, '快照不是有效的 JSON。'); }
  demand(object(v) && Object.keys(v).length === 2 && typeof v.revision === 'string' && v.revision.length <= 64 && object(v.snapshot), '无效的保存请求。'); return v;
}
export async function editorServer(doc, assets, onClose) {
  const ck = 'tern_direct', cookies = new Map(), launches = new Map();
  let authority, origin, timer, active = 0, closed = false, writing = false, pending = 0, queue = Promise.resolve();
  async function serial(fn) { demand(pending < 4, '编辑器正忙，请稍后重试。', 'BUSY'); pending++; const r = queue.then(fn); queue = r.catch(() => {}); try { return await r; } finally { pending--; } }
  const expire = () => { const now = Date.now(); for (const m of [launches, cookies]) for (const [k, u] of m) if (u <= now) m.delete(k); };
  const idle = () => { clearTimeout(timer); if (closed || active) return; expire(); const last = Math.max(0, ...launches.values(), ...cookies.values()); timer = setTimeout(() => { expire(); if (!launches.size && !cookies.size) close(); else idle(); }, Math.max(1, last - Date.now())); };
  const close = () => { if (closed) return; closed = true; clearTimeout(timer); server.close(); server.closeAllConnections(); onClose?.(); };
  const launch = () => { demand(!closed, '编辑器会话已关闭。', 'SESSION_CLOSED'); expire(); demand(launches.size < 64, '尚未使用的打开请求过多。', 'BUSY'); const k = '/launch/' + secret(); launches.set(k, Date.now() + launchMs); idle(); return origin + k; };
  const server = http.createServer({ headersTimeout: 15_000, requestTimeout: 90_000, maxHeaderSize: 16_384 }, (req, res) => {
    res.setHeader('referrer-policy', 'no-referrer'); res.setHeader('cache-control', 'no-store'); res.setHeader('x-content-type-options', 'nosniff'); res.setHeader('x-frame-options', 'DENY'); res.setHeader('cross-origin-resource-policy', 'same-origin'); res.setHeader('content-security-policy', policy);
    const p = req.url, method = req.method, site = req.headers['sec-fetch-site'], dest = req.headers['sec-fetch-dest'];
    if (req.socket.remoteAddress !== '127.0.0.1' || req.headers.host !== authority || (req.headers.origin !== undefined && req.headers.origin !== origin)) return reject(res);
    expire();
    const existing = req.headers.cookie?.split(/;\s*/).find(c => c.startsWith(ck + '='))?.slice(ck.length + 1);
    if (launches.has(p) && method === 'GET') {
      if (dest && dest !== 'document') return reject(res); if (!cookies.has(existing) && cookies.size >= 32) return reject(res, 429);
      const tok = cookies.has(existing) ? existing : secret(); launches.delete(p); cookies.set(tok, Date.now() + idleMs); idle();
      res.writeHead(303, { 'set-cookie': `${ck}=${tok}; HttpOnly; SameSite=Strict; Path=/`, location: '/' }); return res.end();
    }
    if (!cookies.has(existing) || (site && site !== 'same-origin' && site !== 'none') || (method !== 'GET' && method !== 'HEAD' && req.headers.origin !== origin)) return reject(res);
    cookies.set(existing, Date.now() + idleMs); clearTimeout(timer); active++;
    void (async () => {
      if (p === '/api/ping' && method === 'GET') return reject(res, 204);
      if (p === '/api/snapshot' && method === 'GET') return json(res, 200, await serial(() => doc.snapshot()));
      if (method === 'POST' && (p === '/api/save' || p === '/api/export')) {
        demand(!writing, '正在生成 Office 文件，请稍后重试。', 'BUSY'); writing = true; let bytes;
        try { const payload = await requestData(req); if (p === '/api/save') return json(res, 200, await serial(() => doc.save(payload))); bytes = await serial(() => doc.export(payload)); } finally { writing = false; }
        const name = path.basename(doc.name, path.extname(doc.name)) + '-编辑副本.' + doc.format;
        res.writeHead(200, { 'content-type': 'application/vnd.openxmlformats-officedocument.' + (doc.format === 'docx' ? 'wordprocessingml.document' : 'spreadsheetml.sheet'), 'content-length': bytes.length, 'content-disposition': `attachment; filename="edited.${doc.format}"; filename*=UTF-8''${encodeURIComponent(name).replace(/['()*]/g, c => '%' + c.charCodeAt(0).toString(16))}` });
        return res.end(bytes);
      }
      if ((method !== 'GET' && method !== 'HEAD') || (p !== '/' && !/^\/assets\/(?:[\w@+~-][\w@+.~-]*\/)*[\w@+~-][\w@+.~-]*$/.test(p))) return reject(res, 404);
      const file = path.join(assets, p === '/' ? 'index.html' : p.slice(1)), type = media[path.extname(file)]; if (!type) return reject(res, 404);
      const entry = await stat(file).catch(e => { if (e.code !== 'ENOENT') throw e; }); if (!entry?.isFile()) return reject(res, 404);
      res.writeHead(200, { 'content-type': type, 'content-length': entry.size, ...(p !== '/' && { 'cache-control': 'private, max-age=86400, immutable' }) });
      if (method === 'HEAD') return res.end(); await pipeline(createReadStream(file), res);
    })().catch(err => { if (res.headersSent) { res.destroy(); return; } json(res, statusOf[err.code] || 500, errorResult(err)); }).finally(() => { active--; idle(); });
  });
  server.maxConnections = 64; server.on('upgrade', (_r, s) => s.destroy());
  await new Promise((res, rej) => { server.once('error', rej); server.listen(0, '127.0.0.1', () => { server.off('error', rej); res(); }); });
  authority = randomBytes(16).toString('hex') + '.localhost:' + server.address().port; origin = 'http://' + authority;
  return { launch, close };
}
