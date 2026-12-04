import { lstat, realpath, stat } from 'node:fs/promises';
import path from 'node:path';

export function failure(code, message) {
  return Object.assign(new Error(message), { code });
}
export function demand(condition, message, code = 'INVALID_REQUEST') {
  if (!condition) throw failure(code, message);
}
export function object(value) {
  return value !== null && typeof value === 'object' && !Array.isArray(value);
}
export function safeId(value) {
  // IDs are interpolated as individual URL segments in several upstream adapters.
  return typeof value === 'string' && /^[A-Za-z0-9_~-][A-Za-z0-9_.~-]{0,255}$/.test(value);
}
export function localPath(value) {
  demand(typeof value === 'string' && value.trim() && !/[\x00-\x1f]/.test(value), 'Expected a local filesystem path.');
  if (process.platform !== 'win32') return;
  demand(!/^[\\/]{2}|^[A-Za-z]:(?![\\/])|^[\\/](?![\\/])/.test(value), 'Use a local drive path, not a device, network or drive-relative path.');
  const segments = value.replace(/^[A-Za-z]:/, '').split(/[\\/]/);
  demand(segments.every(s => !s || s === '.' || s === '..' || (!/[<>:"|?*]|[ .]$/.test(s) && !/^(?:CON|PRN|AUX|NUL|CLOCK\$|CONIN\$|CONOUT\$|(?:COM|LPT)[1-9¹²³])(?:\.|$)/i.test(s))), 'Invalid Windows path component.');
}
export async function workspaceRoot(value) {
  localPath(value);
  demand(path.isAbsolute(value), 'workspace must be an absolute local directory.');
  const root = await realpath(value);
  localPath(root);
  demand((await stat(root)).isDirectory(), 'workspace must be an existing directory.');
  return root;
}
function within(root, dest) {
  const rel = path.relative(root, dest);
  return rel !== '..' && !rel.startsWith('..' + path.sep) && !path.isAbsolute(rel);
}
// Walk existing ancestors even for a new output. A dangling link is not a missing directory.
export async function scopedPath(root, value, { output = false, directory = false } = {}) {
  localPath(value);
  const candidate = path.resolve(root, value);
  demand(within(root, candidate), 'Path is outside the workspace.', 'SCOPE_DENIED');
  let entry = candidate;
  for (;;) {
    let info;
    try { info = await lstat(entry); }
    catch (error) {
      if (error.code !== 'ENOENT' || !output || entry === root) throw error;
      entry = path.dirname(entry);
      continue;
    }
    // Reject leaf links for writes; do not accidentally overwrite their targets.
    demand(!(output && entry === candidate && info.isSymbolicLink()), 'Output cannot be a link.', 'SCOPE_DENIED');
    const actual = await realpath(entry);
    const dest = path.resolve(actual, path.relative(entry, candidate));
    localPath(dest);
    demand(within(root, dest), 'Path resolves outside the workspace.', 'SCOPE_DENIED');
    const target = await stat(actual);
    if (entry !== candidate || directory) demand(target.isDirectory(), 'Expected a directory.');
    else {
      demand(target.isFile(), 'Expected a regular file.');
      // A hard link can make a workspace write affect an unrelated location.
      if (output) demand(target.nlink === 1, 'Refusing to write through a hard link.', 'SCOPE_DENIED');
    }
    return dest;
  }
}
