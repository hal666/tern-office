import { readFile, stat } from 'node:fs/promises';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { demand, failure, localPath } from './host-scope.mjs';

const revision = '98966af4524c0dda55e44b45a8efec173a10ee52';
const files = ['lib/tern-provider.mjs','lib/worker-child.mjs','artifacts/gateway.cjs','artifacts/unit-content-worker.mjs',
  'artifacts/collaboration-runtime-worker.mjs','artifacts/viewer/index.html','artifacts/render-machine/index.html'];
export const licenseMode = () => process.env.UNIVER_LICENSE || process.env.UNIVER_LICENSE_KEY ?
  (process.env.UNIVER_LICENSE && process.env.UNIVER_LICENSE_KEY ? 'configured' : 'incomplete') : 'evaluation';
export async function engineDirectory(dataDir) {
  localPath(dataDir);
  demand(path.isAbsolute(dataDir), 'dataDir must be an absolute local directory.');
  const directory = process.env.TERN_OFFICE_ENGINE_DIR || path.join(dataDir,'engine');
  localPath(directory);
  demand(path.isAbsolute(directory), 'TERN_OFFICE_ENGINE_DIR must name an absolute local directory.');
  let manifest;
  try { manifest = JSON.parse(await readFile(path.join(directory,'engine.json'),'utf8')); }
  catch (e) {
    throw failure(e.code === 'ENOENT' ? 'ENGINE_NOT_INSTALLED' : 'ENGINE_INCOMPLETE',
      'No readable standalone Univer engine manifest. Build/install the pinned engine under dataDir/engine or set TERN_OFFICE_ENGINE_DIR.');
  }
  demand(manifest?.format === 1 && manifest.upstream === revision && manifest.version === '0.6.2', 'Incompatible engine. Install the tern-office build of upstream v0.6.2 (98966af4524c).','ENGINE_MISMATCH');
  demand(!manifest.platform || manifest.platform === `${process.platform}-${process.arch}`, 'This engine was built for a different platform. Build it on this computer.', 'ENGINE_MISMATCH');
  for (const name of files) {
    const present = await stat(path.join(directory,name)).catch(() => null);
    demand(present?.isFile(), `Incomplete engine: missing ${name}. Rebuild/install the standalone engine.`, 'ENGINE_INCOMPLETE');
  }
  for (const name of ['artifacts/worker-chunks','artifacts/viewer/assets','artifacts/render-machine/assets','node_modules']) {
    const present = await stat(path.join(directory,name)).catch(() => null);
    demand(present?.isDirectory(), `Incomplete engine: missing ${name}. Rebuild/install the standalone engine.`, 'ENGINE_INCOMPLETE');
  }
  demand(licenseMode() !== 'incomplete','Configure the matching UNIVER_LICENSE and UNIVER_LICENSE_KEY together, or remove both for SDK evaluation.', 'LICENSE_CONFIGURATION');
  return directory;
}
export async function loadEngine(dataDir) {
  const directory = await engineDirectory(dataDir);
  let module;
  try { module = await import(pathToFileURL(path.join(directory,'lib','tern-provider.mjs')).href); }
  catch (e) { throw failure('ENGINE_LOAD_FAILED',`Engine provider failed to load (${e.code || e.name}); install the complete engine including its dependencies for this Node version.`); }
  demand(typeof module.createOfficeService === 'function', 'Engine does not expose createOfficeService.', 'ENGINE_MISMATCH');
  return module.createOfficeService;
}
// Provider errors go to a local operator, but raw child stderr, env secrets or internal gateway
// authorization headers never belong in stdout, browser API responses or an MCP tool result.
export function errorResult(error) {
  let message = typeof error?.message === 'string' ? error.message : 'Operation failed.';
  for (const name of ['UNIVER_LICENSE','UNIVER_LICENSE_KEY']) {
    const value = process.env[name]; if (value) message = message.replaceAll(value,'[redacted]');
  }
  return {ok:false,code:/^[A-Z][A-Z0-9_]{0,79}$/.test(error?.code) ? error.code : 'OFFICE_ERROR',
    error:message.replace(/\bBearer\s+[^\s"']+/gi,'Bearer [redacted]').split(/\r?\n/,1)[0].slice(0,1024)};
}
