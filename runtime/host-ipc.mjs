import net from 'node:net';
import path from 'node:path';
import { tmpdir } from 'node:os';
import { mkdir, writeFile, readFile, link, unlink, copyFile, realpath } from 'node:fs/promises';
import { constants } from 'node:fs';
import { randomBytes, createHmac, timingSafeEqual } from 'node:crypto';
import { demand } from './host-scope.mjs';

const nonce = () => randomBytes(32).toString('hex');
const mac = (key,value) => createHmac('sha256', key).update(value).digest('hex');
const hex = value => typeof value === 'string' && /^[a-f0-9]{64}$/.test(value);
function valid(got, expected) { return hex(got) && timingSafeEqual(Buffer.from(got),Buffer.from(expected)); }
export async function address({workspace, dataDir, file}) {
  // No bearer material in command lines, pipe names or the document. User-private Tern data
  // supplies the trust root, also on Windows where pipe names alone are not credentials.
  const dir = path.join(dataDir, 'host-private');
  await mkdir(dir,{recursive:true,mode:0o700});
  const keyPath = path.join(dir,'ipc-key');
  let key;
  try { key = await readFile(keyPath); } catch (e) {
    if (e.code !== 'ENOENT') throw e;
    const temp = path.join(dir, nonce());
    await writeFile(temp,randomBytes(32),{mode:0o600,flag:'wx'});
    try { try { await link(temp,keyPath); }
      catch (err) { if (['EPERM','ENOSYS','ENOTSUP','EOPNOTSUPP'].includes(err.code)) await copyFile(temp,keyPath,constants.COPYFILE_EXCL); else throw err; }
    } catch (err) { if (err.code !== 'EEXIST') throw err; }
    finally { await unlink(temp); }
    key = await readFile(keyPath);
  }
  demand(key.length === 32,'Invalid private IPC configuration.');
  // Never join a differently scoped, differently licensed or differently privileged provider.
  const normalize = value => process.platform === 'win32' ? value.toLowerCase() : value;
  const tag = JSON.stringify([normalize(workspace),normalize(file || ''),normalize(await realpath(dataDir)),process.execPath,
    process.env.TERN_OFFICE_ENGINE_DIR,process.env.TERN_OFFICE_TRUSTED_CODE,process.env.UNIVER_LICENSE,process.env.UNIVER_LICENSE_KEY]);
  const name = 'tern-office-' + mac(key,'pipe:' + tag).slice(0,40);
  return {key:mac(key,'auth:' + tag), pipe:process.platform === 'win32' ? '\\\\.\\pipe\\' + name : process.platform === 'linux' ? '\0'+name : path.join(tmpdir(),name)};
}
// One half-duplex JSON record per turn. An extra frame never becomes a second request.
export function recv(socket, max) {
  return new Promise((resolve,reject) => {
    const chunks = []; let length = 0;
    const off = () => { socket.off('data',data); socket.off('error',bad); socket.off('close',closed); socket.off('end',closed); socket.pause(); };
    const bad = e => { off(); reject(e); };
    const closed = () => bad(new Error('Office IPC connection closed.'));
    const data = chunk => {
      length += chunk.length;
      if (length > max) { bad(new Error('Office IPC frame too large.')); socket.destroy(); return; }
      const nl = chunk.indexOf(10);
      if (nl < 0) { chunks.push(chunk); return; }
      off();
      try { demand(nl === chunk.length-1, 'Invalid IPC frame.'); chunks.push(chunk.subarray(0,nl)); resolve(JSON.parse(Buffer.concat(chunks).toString('utf8'))); }
      catch (e) { reject(e); }
    };
    socket.on('data',data); socket.once('error',bad); socket.once('close',closed); socket.once('end',closed); socket.resume();
  });
}
const send = (socket,value) => socket.write(JSON.stringify(value)+'\n');
export async function rpc(endpoint, request) {
  const socket = net.connect(endpoint.pipe);
  try {
    await new Promise((resolve,reject) => {
      const failed = e => reject(Object.assign(e,{connectFailed:true}));
      socket.once('error',failed);
      socket.once('connect',() => { socket.off('error',failed); resolve(); });
    });
    socket.on('error',() => {}); // recv() surfaces errors while a frame is pending
    socket.setTimeout(180_000, () => socket.destroy(new Error('Office IPC timed out.')));
    const challenge = nonce(); send(socket, challenge);
    const answer = await recv(socket,512);
    demand(hex(answer.nonce) && valid(answer.mac,mac(endpoint.key,'server:'+challenge+answer.nonce)), 'Provider host authentication failed.', 'IPC_AUTH_FAILED');
    send(socket,{auth:mac(endpoint.key,'client:'+challenge+answer.nonce),request});
    return await recv(socket,128*1024*1024);
  } finally { socket.destroy(); }
}
export async function serveRpc(socket, endpoint, run) {
  socket.on('error',() => {});
  socket.setTimeout(10000,() => socket.destroy());
  try {
    const challenge = await recv(socket,128);
    demand(hex(challenge),'Invalid host challenge.');
    const n = nonce(); send(socket,{nonce:n, mac:mac(endpoint.key,'server:'+challenge+n)});
    const frame = await recv(socket,3*1024*1024);
    demand(valid(frame?.auth, mac(endpoint.key,'client:'+challenge+n)), 'Invalid host authorization.');
    socket.setTimeout(0);
    const abort = new AbortController();
    // Peer death aborts cancellable provider workers. An uncertain mutation is NEVER retried.
    const cancel = () => abort.abort();
    socket.once('end',cancel); socket.once('close',cancel); socket.resume();
    const result = await run(frame.request,abort.signal);
    if (!socket.destroyed) socket.end(JSON.stringify(result)+'\n');
  } catch { socket.destroy(); }
}
