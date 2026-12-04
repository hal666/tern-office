import net from 'node:net';
import { address, serveRpc } from './host-ipc.mjs';
import { loadEngine, licenseMode, errorResult } from './host-engine.mjs';
import { startViewer } from './host-viewer.mjs';
import { toolArguments, toolName, invokeTool } from './host-tools.mjs';
import { demand } from './host-scope.mjs';
import { containerCommand } from './container.mjs';

// The CLI has a single JSON stdout channel. Provider imports/worker console output live only in
// this stdio-isolated process; gateway authentication never becomes part of its RPC interface.
async function own(scope) {
  if (scope.op === 'engine-status') {
    const create = await loadEngine(scope.dataDir);
    const service = await create({workspace:scope.workspace,dataDir:scope.dataDir});
    try { return {ok:true,available:true,provider:'loaded',unitContent:await service.unitContentStatus(),licenseMode:licenseMode(),trustedCode:process.env.TERN_OFFICE_TRUSTED_CODE === '1'}; }
    finally { await service.dispose(); }
  }
  const endpoint = await address(scope);
  const viewers = new Set();
  let servicePromise, active = 0, timer, closing = false, queue = Promise.resolve();
  const server = net.createServer(socket => { void serveRpc(socket,endpoint,handle); });
  server.maxConnections = 32;
  function idle() {
    clearTimeout(timer);
    if (!closing && active === 0 && viewers.size === 0) timer = setTimeout(() => { void shutdown(); }, 60_000);
  }
  async function shutdown() {
    if (closing) return;
    closing = true; clearTimeout(timer); server.close();
    try { await Promise.all(Array.from(viewers,v => v.close())); }
    finally { await (await servicePromise?.catch(() => null))?.dispose(); }
  }
  async function operation(request, signal) {
    signal.throwIfAborted();
    demand(!closing,'This file owner has closed.', 'OWNER_CLOSED');
    if (request.op === 'close') { await shutdown(); return {ok:true,closed:true}; }
    demand(request.op === 'tool' || request.op === 'open', 'Unsupported owner operation.');
    if (scope.file) {
      const check = await containerCommand({op:'status',workspace:scope.workspace,file:scope.file});
      demand(check.file === scope.file,'File identity changed after authorization.', 'SCOPE_DENIED');
    }
    if (!servicePromise) servicePromise = loadEngine(scope.dataDir).then(create => create({workspace:scope.workspace,dataDir:scope.dataDir,...(scope.file && {file:scope.file})}));
    const service = await servicePromise;
    if (request.op === 'open') {
      demand(scope.file && viewers.size < 16,'No file or too many viewers open.');
      const view = await startViewer(service,{workspace:scope.workspace,file:scope.file,worktreeId:request.worktreeId,unitId:request.unitId}, {onClose:() => { viewers.delete(view); idle(); }});
      viewers.add(view); if (signal.aborted) { await view.close(); signal.throwIfAborted(); }
      return {ok:true,url:view.url};
    }
    const name = toolName(request.tool);
    const args = await toolArguments(name,request.args,scope.workspace);
    return invokeTool(service,name,{...args,workspace:scope.workspace,...(scope.file && {file:scope.file})},signal);
  }
  async function handle(request,signal) {
    clearTimeout(timer); active++;
    const task = queue.then(() => operation(request,signal));
    queue = task.catch(() => {});
    try { return await task; } catch (e) { return errorResult(e); }
    finally { active--; idle(); }
  }
  try {
    await new Promise((resolve,reject) => { server.once('error',reject); server.listen(endpoint.pipe,resolve); });
  } catch (e) { if (e.code === 'EADDRINUSE') return {ok:true}; throw e; }
  process.once('SIGTERM',() => { void shutdown(); });
  process.once('SIGINT',() => { void shutdown(); });
  idle(); return {ok:true};
}
process.once('message', async scope => {
  let result;
  try { result = await own(scope); } catch (e) { result = errorResult(e); }
  if (process.connected) process.send(result,() => { if (process.connected) process.disconnect(); });
});
