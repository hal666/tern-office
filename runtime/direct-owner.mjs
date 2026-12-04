import net from 'node:net';
import { address, serveRpc } from './host-ipc.mjs';
import { errorResult } from './host-engine.mjs';
import { demand } from './host-scope.mjs';
import { editorInstallation, documentSession } from './direct-document.mjs';
import { editorServer } from './direct-http.mjs';

async function own(scope){
  const endpoint=await address(scope);let starting,view,timer,closing=false;
  function close(){if(closing)return;closing=true;clearTimeout(timer);control.close();view?.close();}
  async function start(){const engine=await editorInstallation(scope.dataDir,scope.file),doc=await documentSession(scope,engine);await doc.snapshot();return view=await editorServer(doc,engine.assets,close);}
  const control=net.createServer(s=>{void serveRpc(s,endpoint,async request=>{
    try{
      demand(request && Object.keys(request).length===1 && !closing,'会话已关闭或请求无效。');
      if(request.op==='direct-close'){close();return {ok:true};}
      demand(request.op==='direct-open','不支持的操作。');
      clearTimeout(timer);starting??=start();const open=await starting;
      if(closing){open.close();throw Error('会话已关闭。');}
      return {ok:true,url:open.launch()};
    }
    catch(e){if(!view)close();return errorResult(e);}
  });});
  control.maxConnections=16;
  try{await new Promise((resolve,reject)=>{control.once('error',reject);control.listen(endpoint.pipe,()=>{control.off('error',reject);resolve();});});}
  catch(e){if(e.code==='EADDRINUSE')return {ok:true};throw e;}
  timer=setTimeout(close,30_000);process.once('SIGTERM',close);process.once('SIGINT',close);return {ok:true};
}
process.once('message',async scope=>{let r;try{r=await own(scope);}catch(e){r=errorResult(e);}if(process.connected)process.send(r,()=>{if(process.connected)process.disconnect();});});
