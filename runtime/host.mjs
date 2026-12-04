import { fork } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { realpath } from 'node:fs/promises';
import path from 'node:path';
import { address, rpc } from './host-ipc.mjs';
import { engineDirectory, errorResult, licenseMode } from './host-engine.mjs';
import { demand, failure, localPath, object, safeId, scopedPath, workspaceRoot } from './host-scope.mjs';
import { toolArguments, toolName } from './host-tools.mjs';

const container = async req => (await import('./container.mjs')).containerCommand(req);
function unwrap(value) {
  if (value?.ok === false) throw failure(value.code || 'OFFICE_ERROR',value.error || 'Office operation failed.');
  demand(value?.ok === true,'Invalid Office host response.', 'OWNER_PROTOCOL');
  return value;
}
function spawnOwner(scope) {
  return new Promise((resolve,reject) => {
    const child = fork(fileURLToPath(new URL('./host-owner.mjs',import.meta.url)),[],{
      execArgv:[],detached:true,windowsHide:true,stdio:['ignore','ignore','ignore','ipc'],
    });
    let finished = false;
    const stop = fn => v => {
      if (finished) return; finished = true; clearTimeout(timer);
      child.unref(); fn(v);
    };
    const timer = setTimeout(() => { child.kill(); fail(failure('OWNER_TIMEOUT','The standalone provider took too long to initialize.')); }, 90_000);
    const fail = stop(reject);
    child.once('message',stop(resolve)); child.once('error',fail);
    child.once('exit',() => fail(failure('OWNER_START_FAILED','The standalone provider exited before it was ready.')));
    child.send(scope, e => { if (e) fail(e); });
  });
}
const unavailable = e => e.code === 'ENOENT' || e.code === 'ECONNREFUSED';
async function ownerCall(scope, request) {
  const endpoint = await address(scope);
  try { return unwrap(await rpc(endpoint,request)); }
  catch (e) {
    // Retry *only* a failure to connect. Never replay a request once sent (or a Provider's ENOENT).
    if (!e.connectFailed || !unavailable(e)) throw e;
    if (request.op === 'close') return {ok:true,closed:false};
  }
  unwrap(await spawnOwner(scope));
  return unwrap(await rpc(endpoint,request));
}
const typeIds = {doc:1,sheet:2,slide:3,base:5,board:6};
function offlineResult(name, summary) {
  const file = summary.file;
  if (name === 'new') return {ok:true,operation:'new',file,result:{filePath:file,created:true}};
  return {ok:true,operation:'status',file,result:{trunk:{units:summary.units.map(u => ({unitId:u.id,name:u.name,kind:u.kind,type:typeIds[u.kind],headRevision:u.revision}))},
    worktrees:summary.worktrees.map(w => ({worktreeId:w.id,name:w.name,status:w.status}))}};
}
async function protect(paths, roots) {
  for (const root of roots) {
    const actual = await realpath(root).catch(e => { if (e.code !== 'ENOENT') throw e; return path.resolve(root); });
    for (const value of paths) if (value) {
      const rel = path.relative(actual,value);
      demand(rel === '..' || rel.startsWith('..'+path.sep) || path.isAbsolute(rel), 'Provider installation and private host state are not workspace documents.', 'SCOPE_DENIED');
    }
  }
}
/** Trusted local ingress. Browser requests never pass through this dispatcher. */
export async function dispatch(req) {
  const [major,minor] = process.versions.node.split('.').map(Number);
  demand(major > 22 || (major === 22 && minor >= 19), 'Install Node.js 22.19 or newer.', 'NODE_VERSION');
  demand(object(req) && typeof req.op === 'string','Expected a JSON request object.');
  const {op} = req;
  if (op === 'quick-import') return (await import('./quick-import.mjs')).quickImport(req,dispatch);
  const workspace = await workspaceRoot(req.workspace);
  if (['new','copy','status'].includes(op)) return {ok:true,...await container({op,workspace,file:req.file,output:req.output})};
  demand(['open','engine-status','tool','close'].includes(op),'Unsupported Office operation.');
  const name = op === 'tool' ? toolName(req.tool) : null;
  const args = name ? await toolArguments(name,req.args ?? {},workspace) : null;
  if (name === 'new' || (name === 'status' && Object.keys(args).length === 0)) return offlineResult(name,await container({op:name,workspace,file:req.file}));
  if (name === 'execute') demand(process.env.TERN_OFFICE_TRUSTED_CODE === '1','Execute runs trusted local code, not sandboxed code. Only a local operator can enable TERN_OFFICE_TRUSTED_CODE=1.', 'TRUSTED_CODE_REQUIRED');
  const dataDir = req.dataDir;
  localPath(dataDir); demand(path.isAbsolute(dataDir), 'dataDir must be an absolute local directory.');
  if (op === 'engine-status') {
    try { await engineDirectory(dataDir); return unwrap(await spawnOwner({op,workspace,dataDir})); }
    catch (e) { const {error:reason,code} = errorResult(e); return {ok:true,available:false,licenseMode:licenseMode(),code,reason}; }
  }
  const fileFree = name === 'api' || name === 'resources';
  // An operator must be able to release an owner even if the document was moved or damaged.
  const file = op === 'close' ? await scopedPath(workspace,req.file,{output:true}) :
    fileFree ? undefined : (await container({op:'status',workspace,file:req.file})).file;
  for (const k of ['worktreeId','unitId']) if (op === 'open' && req[k] !== undefined) demand(safeId(req[k]),`Invalid ${k}.`);
  if (op !== 'close') await engineDirectory(dataDir);
  await protect([file,args?.output,args?.source,args?.codeFile],[path.join(dataDir,'host-private'),process.env.TERN_OFFICE_ENGINE_DIR || path.join(dataDir,'engine')]);
  return ownerCall({workspace,dataDir,file}, name ? {op,tool:name,args} : {op,worktreeId:req.worktreeId,unitId:req.unitId});
}
