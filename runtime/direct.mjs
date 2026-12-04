import { fork } from 'node:child_process';
import { lstat, realpath } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import path from 'node:path';
import { address, rpc } from './host-ipc.mjs';
import { demand, failure, localPath, scopedPath, workspaceRoot } from './host-scope.mjs';
import { editorInstallation } from './direct-document.mjs';

function outside(root,file){const rel=path.relative(root,file);return rel==='..' || rel.startsWith('..'+path.sep) || path.isAbsolute(rel);}
const unwrap=r=>{if(r?.ok!==true)throw failure(r?.code || 'DIRECT_FAILED',r?.error || '无法启动完整编辑器。');return r;};
function spawn(scope){
  return new Promise((resolve,reject)=>{
    // Tern launches the CLI inside the plugin. A long-lived Windows child must not
    // inherit that working directory: it would prevent `tern plugin install --force`.
    const child=fork(fileURLToPath(new URL('./direct-owner.mjs',import.meta.url)),[],{cwd:scope.dataDir,execArgv:[],detached:true,windowsHide:true,stdio:['ignore','ignore','ignore','ipc']});
    const timeout=setTimeout(()=>{child.kill();finish(reject,failure('DIRECT_TIMEOUT','启动本机编辑器超时。'));},30_000);
    let done=false;
    function finish(fn,arg){if(done)return;done=true;clearTimeout(timeout);child.unref();fn(arg);}
    child.once('error',err=>finish(reject,err));child.once('message',r=>finish(resolve,r));child.once('exit',()=>finish(reject,failure('DIRECT_FAILED','本机编辑器进程未能启动。')));
    child.send(scope,err=>{if(err)finish(reject,err);});
  });
}
/** Trusted native/CLI ingress only. The web API has no document- or path-selection operation. */
export async function openDocument(req) {
  const workspace=await workspaceRoot(req.workspace);
  const selected=path.resolve(workspace,req.file);const file=await scopedPath(workspace,req.file);
  demand(!(await lstat(selected)).isSymbolicLink(),'请选择本地普通 Office 文件，而不是链接。','SCOPE_DENIED');
  demand(/\.(?:docx?|xlsx?)$/i.test(file),'只支持 .doc、.docx、.xls 和 .xlsx 文件。','UNSUPPORTED_FORMAT');
  localPath(req.dataDir);demand(path.isAbsolute(req.dataDir),'dataDir must be an absolute local directory.');
  const engine=await editorInstallation(req.dataDir,file),dataDir=await realpath(req.dataDir).catch(e=>{if(e.code==='ENOENT')return path.resolve(req.dataDir);throw e;});
  const priv=path.join(dataDir,'host-private');const privateRoot=await realpath(priv).catch(e=>{if(e.code==='ENOENT')return priv;throw e;});
  demand(outside(engine.root,file) && outside(privateRoot,file),'此文件位于编辑器专用目录中。','SCOPE_DENIED');
  // Canonical source identity, independent of which enclosing workspace launched the CLI.
  const scope={file,dataDir,workspace:path.dirname(file)},endpoint=await address(scope),request={op:'direct-open'};
  try{return unwrap(await rpc(endpoint,request));}catch(e){if(!e.connectFailed || !['ENOENT','ECONNREFUSED'].includes(e.code))throw e;}
  unwrap(await spawn(scope));return unwrap(await rpc(endpoint,request));
}
