import { fork } from 'node:child_process';
import { lstat, realpath } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import path from 'node:path';
import { address, rpc } from './host-ipc.mjs';
import { demand, failure, localPath, scopedPath, within, workspaceRoot } from './host-scope.mjs';
import { editorInstallation } from './direct-document.mjs';

const unwrap = r => { if (r?.ok !== true) throw failure(r?.code || 'DIRECT_FAILED', r?.error || '无法启动完整编辑器。'); return r; };
const realOr = p => realpath(p).catch(e => { if (e.code === 'ENOENT') return path.resolve(p); throw e; });
function spawn(scope) {
  return new Promise((resolve, reject) => {
    const child = fork(fileURLToPath(new URL('./direct-owner.mjs', import.meta.url)), [], { cwd: scope.dataDir, execArgv: [], detached: true, windowsHide: true, stdio: ['ignore', 'ignore', 'ignore', 'ipc'] });
    const timeout = setTimeout(() => { child.kill(); finish(reject, failure('DIRECT_TIMEOUT', '启动本机编辑器超时。')); }, 30_000);
    let done = false;
    function finish(fn, arg) { if (done) return; done = true; clearTimeout(timeout); child.unref(); fn(arg); }
    child.once('error', e => finish(reject, e)); child.once('message', r => finish(resolve, r));
    child.once('exit', () => finish(reject, failure('DIRECT_FAILED', '本机编辑器进程未能启动。')));
    child.send(scope, e => { if (e) finish(reject, e); });
  });
}
export async function openDocument(req) {
  const workspace = await workspaceRoot(req.workspace), selected = path.resolve(workspace, req.file), file = await scopedPath(workspace, req.file);
  demand(!(await lstat(selected)).isSymbolicLink(), '请选择本地普通 Office 文件，而不是链接。', 'SCOPE_DENIED');
  demand(/\.(?:docx?|xlsx?)$/i.test(file), '只支持 .doc、.docx、.xls 和 .xlsx 文件。', 'UNSUPPORTED_FORMAT');
  localPath(req.dataDir); demand(path.isAbsolute(req.dataDir), 'dataDir must be an absolute local directory.');
  const [engine, dataDir] = await Promise.all([editorInstallation(req.dataDir, file), realOr(req.dataDir)]);
  const privateRoot = await realOr(path.join(dataDir, 'host-private'));
  demand(!within(engine.root, file) && !within(privateRoot, file), '此文件位于编辑器专用目录中。', 'SCOPE_DENIED');
  const scope = { file, dataDir, workspace: path.dirname(file) }, endpoint = await address(scope), request = { op: 'direct-open' };
  try { return unwrap(await rpc(endpoint, request)); } catch (e) { if (!e.connectFailed || !['ENOENT', 'ECONNREFUSED'].includes(e.code)) throw e; }
  unwrap(await spawn(scope)); return unwrap(await rpc(endpoint, request));
}
