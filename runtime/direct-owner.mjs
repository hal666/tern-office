import net from 'node:net';
import { address, serveRpc } from './host-ipc.mjs';
import { demand, errorResult } from './host-scope.mjs';
import { documentSession, editorInstallation } from './direct-document.mjs';
import { editorServer } from './direct-http.mjs';

async function own(scope) {
  const endpoint = await address(scope); let starting, view, timer, closing = false;
  const close = () => { if (closing) return; closing = true; clearTimeout(timer); control.close(); view?.close(); };
  const start = async () => { const eng = await editorInstallation(scope.dataDir, scope.file), doc = await documentSession(scope, eng); await doc.snapshot(); return view = await editorServer(doc, eng.assets, close); };
  const control = net.createServer(s => {
    void serveRpc(s, endpoint, async req => {
      try {
        demand(req && Object.keys(req).length === 1 && !closing, '会话已关闭或请求无效。');
        if (req.op === 'direct-close') { close(); return { ok: true }; }
        demand(req.op === 'direct-open', '不支持的操作。');
        clearTimeout(timer); const open = await (starting ??= start());
        if (closing) { open.close(); throw Error('会话已关闭。'); }
        return { ok: true, url: open.launch() };
      } catch (e) { if (!view) close(); return errorResult(e); }
    });
  });
  control.maxConnections = 16;
  try { await new Promise((res, rej) => { control.once('error', rej); control.listen(endpoint.pipe, () => { control.off('error', rej); res(); }); }); }
  catch (e) { if (e.code === 'EADDRINUSE') return { ok: true }; throw e; }
  timer = setTimeout(close, 30_000); process.once('SIGINT', close); return { ok: true };
}
process.once('message', async scope => { let r; try { r = await own(scope); } catch (e) { r = errorResult(e); } if (process.connected) process.send(r, () => { if (process.connected) process.disconnect(); }); });
