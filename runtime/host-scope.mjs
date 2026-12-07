import { lstat, realpath, stat } from 'node:fs/promises';
import path from 'node:path';

export const failure = (code, message) => Object.assign(new Error(message), { code });
export const demand = (cond, message, code = 'INVALID_REQUEST') => { if (!cond) throw failure(code, message); };
export const object = v => v !== null && typeof v === 'object' && !Array.isArray(v);
export const within = (root, dest) => { const rel = path.relative(root, dest); return rel !== '..' && !rel.startsWith('..' + path.sep) && !path.isAbsolute(rel); };
export function errorResult(error) {
  let msg = typeof error?.message === 'string' ? error.message : 'Operation failed.';
  for (const name of ['UNIVER_LICENSE', 'UNIVER_LICENSE_KEY']) { const v = process.env[name]; if (v) msg = msg.replaceAll(v, '[redacted]'); }
  return { ok: false, code: /^[A-Z][A-Z0-9_]{0,79}$/.test(error?.code) ? error.code : 'OFFICE_ERROR', error: msg.replace(/\bBearer\s+[^\s"']+/gi, 'Bearer [redacted]').split(/\r?\n/, 1)[0].slice(0, 1024) };
}
export function localPath(value) {
  demand(typeof value === 'string' && value.trim() && !/[\x00-\x1f]/.test(value), 'Expected a local filesystem path.');
  demand(!/^[\\/]{2}|^[A-Za-z]:(?![\\/])|^[\\/](?![\\/])/.test(value), 'Use a local drive path, not a device, network or drive-relative path.');
  const segs = value.replace(/^[A-Za-z]:/, '').split(/[\\/]/);
  demand(segs.every(s => !s || s === '.' || s === '..' || (!/[<>:"|?*]|[ .]$/.test(s) && !/^(?:CON|PRN|AUX|NUL|CLOCK\$|CONIN\$|CONOUT\$|(?:COM|LPT)[1-9¹²³])(?:\.|$)/i.test(s))), 'Invalid Windows path component.');
}
export async function workspaceRoot(value) {
  localPath(value); demand(path.isAbsolute(value), 'workspace must be an absolute local directory.');
  const root = await realpath(value); localPath(root); demand((await stat(root)).isDirectory(), 'workspace must be an existing directory.');
  return root;
}
export async function scopedPath(root, value) {
  localPath(value);
  const candidate = path.resolve(root, value);
  demand(within(root, candidate), 'Path is outside the workspace.', 'SCOPE_DENIED');
  await lstat(candidate);
  const dest = await realpath(candidate);
  localPath(dest);
  demand(within(root, dest), 'Path resolves outside the workspace.', 'SCOPE_DENIED');
  demand((await stat(dest)).isFile(), 'Expected a regular file.');
  return dest;
}
