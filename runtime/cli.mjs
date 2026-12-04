import { dispatch } from './host.mjs';
import { errorResult } from './host-engine.mjs';

let result;
try {
  const chunks = []; let length = 0;
  for await (const chunk of process.stdin) {
    length += chunk.length;
    if (length > 2 * 1024 * 1024) throw Object.assign(new Error('Office request exceeds 2 MiB.'),{code:'REQUEST_TOO_LARGE'});
    chunks.push(chunk);
  }
  let request;
  try { request = JSON.parse(Buffer.concat(chunks).toString('utf8')); }
  catch { throw Object.assign(new Error('Expected one JSON request on stdin.'),{code:'INVALID_JSON'}); }
  result = await dispatch(request);
} catch (error) { result = errorResult(error); }
process.stdout.write(JSON.stringify(result) + '\n');
if (!result.ok) process.exitCode = 1;
