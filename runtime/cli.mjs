import { demand, errorResult, failure, object } from './host-scope.mjs';

let result;
try {
  const chunks = []; let len = 0;
  for await (const chunk of process.stdin) {
    if ((len += chunk.length) > 2 * 1024 * 1024) throw failure('REQUEST_TOO_LARGE', 'Office request exceeds 2 MiB.');
    chunks.push(chunk);
  }
  let req;
  try { req = JSON.parse(Buffer.concat(chunks, len).toString('utf8')); }
  catch { throw failure('INVALID_JSON', 'Expected one JSON request on stdin.'); }
  demand(process.platform === 'win32', '高级编辑器仅支持 Windows。', 'UNSUPPORTED_PLATFORM');
  const [maj, min] = process.versions.node.split('.').map(Number);
  demand(maj > 22 || (maj === 22 && min >= 19), '请安装 Node.js 22.19 或更高版本。', 'NODE_VERSION');
  demand(object(req) && req.op === 'direct-open', 'Expected a request to open one local Office document.');
  result = await (await import('./direct.mjs')).openDocument(req);
} catch (error) { result = errorResult(error); }
process.stdout.write(JSON.stringify(result) + '\n');
if (!result.ok) process.exitCode = 1;
