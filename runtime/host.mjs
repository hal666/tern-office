import { demand, object } from './host-scope.mjs';

/** Trusted ingress from a native Office pane. Browser requests do not use the CLI. */
export async function dispatch(request) {
  demand(process.platform === 'win32', '高级编辑器仅支持 Windows。', 'UNSUPPORTED_PLATFORM');
  const [major, minor] = process.versions.node.split('.').map(Number);
  demand(major > 22 || (major === 22 && minor >= 19), '请安装 Node.js 22.19 或更高版本。', 'NODE_VERSION');
  demand(object(request) && request.op === 'direct-open', 'Expected a request to open one local Office document.');
  return (await import('./direct.mjs')).openDocument(request);
}
