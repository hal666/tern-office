import net from 'node:net';
import path from 'node:path';
import { copyFile, link, mkdir, readFile, realpath, unlink, writeFile } from 'node:fs/promises';
import { constants } from 'node:fs';
import { createHmac, randomBytes, timingSafeEqual } from 'node:crypto';
import { demand } from './host-scope.mjs';

const nonce = () => randomBytes(32).toString('hex'), mac = (k, v) => createHmac('sha256', k).update(v).digest('hex');
const hex = v => typeof v === 'string' && /^[a-f0-9]{64}$/.test(v), valid = (g, e) => hex(g) && timingSafeEqual(Buffer.from(g), Buffer.from(e));
const send = (s, v) => s.write(JSON.stringify(v) + '\n');

export async function address({ workspace, dataDir, file }) {
  const dir = path.join(dataDir, 'host-private'), keyPath = path.join(dir, 'ipc-key'); await mkdir(dir, { recursive: true });
  let key; try { key = await readFile(keyPath); } catch (e) {
    if (e.code !== 'ENOENT') throw e;
    const temp = path.join(dir, nonce()); await writeFile(temp, randomBytes(32), { flag: 'wx' });
    try { try { await link(temp, keyPath); } catch (err) { if (['EPERM', 'ENOSYS', 'ENOTSUP', 'EOPNOTSUPP'].includes(err.code)) await copyFile(temp, keyPath, constants.COPYFILE_EXCL); else throw err; } }
    catch (err) { if (err.code !== 'EEXIST') throw err; } finally { await unlink(temp); }
    key = await readFile(keyPath);
  }
  demand(key.length === 32, 'Invalid private IPC configuration.');
  const tag = JSON.stringify(['direct-v1', workspace.toLowerCase(), file.toLowerCase(), (await realpath(dataDir)).toLowerCase(), process.execPath, process.env.TERN_OFFICE_ENGINE_DIR, process.env.UNIVER_LICENSE, process.env.UNIVER_LICENSE_KEY]);
  return { key: mac(key, 'auth:' + tag), pipe: '\\\\.\\pipe\\tern-office-' + mac(key, 'pipe:' + tag).slice(0, 40) };
}
export function recv(socket, max) {
  return new Promise((resolve, reject) => {
    const chunks = []; let len = 0;
    const off = () => { socket.off('data', data); socket.off('error', bad); socket.off('close', closed); socket.off('end', closed); socket.pause(); };
    const bad = e => { off(); reject(e); }, closed = () => bad(new Error('Office IPC connection closed.'));
    const data = chunk => {
      if ((len += chunk.length) > max) { bad(new Error('Office IPC frame too large.')); socket.destroy(); return; }
      const nl = chunk.indexOf(10); if (nl < 0) { chunks.push(chunk); return; }
      off(); try { demand(nl === chunk.length - 1, 'Invalid IPC frame.'); chunks.push(chunk.subarray(0, nl)); resolve(JSON.parse(Buffer.concat(chunks).toString('utf8'))); } catch (e) { reject(e); }
    };
    socket.on('data', data); socket.once('error', bad); socket.once('close', closed); socket.once('end', closed); socket.resume();
  });
}
export async function rpc(endpoint, request) {
  const s = net.connect(endpoint.pipe);
  try {
    await new Promise((res, rej) => { const f = e => rej(Object.assign(e, { connectFailed: true })); s.once('error', f); s.once('connect', () => { s.off('error', f); res(); }); });
    s.on('error', () => {}); s.setTimeout(180_000, () => s.destroy(new Error('Office IPC timed out.')));
    const ch = nonce(); send(s, ch); const ans = await recv(s, 512);
    demand(hex(ans.nonce) && valid(ans.mac, mac(endpoint.key, 'server:' + ch + ans.nonce)), 'Provider host authentication failed.', 'IPC_AUTH_FAILED');
    send(s, { auth: mac(endpoint.key, 'client:' + ch + ans.nonce), request }); return await recv(s, 128 * 1024 * 1024);
  } finally { s.destroy(); }
}
export async function serveRpc(socket, endpoint, run) {
  socket.on('error', () => {}); socket.setTimeout(10000, () => socket.destroy());
  try {
    const ch = await recv(socket, 128); demand(hex(ch), 'Invalid host challenge.');
    const n = nonce(); send(socket, { nonce: n, mac: mac(endpoint.key, 'server:' + ch + n) });
    const frame = await recv(socket, 3 * 1024 * 1024); demand(valid(frame?.auth, mac(endpoint.key, 'client:' + ch + n)), 'Invalid host authorization.');
    socket.setTimeout(0); socket.resume(); const res = await run(frame.request);
    if (!socket.destroyed) socket.end(JSON.stringify(res) + '\n');
  } catch { socket.destroy(); }
}
