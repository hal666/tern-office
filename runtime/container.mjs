import { closeSync, constants, copyFileSync, linkSync, lstatSync, mkdtempSync, openSync, readSync, realpathSync, rmSync, statSync } from 'node:fs';
import { basename, dirname, extname, isAbsolute, join, relative, resolve, sep } from 'node:path';
import { backup, DatabaseSync } from 'node:sqlite';
import { columns, createSchema, versions } from './storage/v3.mjs';

// UniverType from @univerjs/protocol 1.6.2 (Apache-2.0, DreamNum Co., Ltd.).
const kinds = new Map([[1, 'doc'], [2, 'sheet'], [3, 'slide'], [5, 'base'], [6, 'board']]);
const sidecars = ['-journal', '-wal', '-shm'];
const sqliteMagic = Buffer.from('SQLite format 3\0', 'ascii');

function fail(code, message) {
  throw Object.assign(new Error(message), { code });
}

function checkPath(value) {
  if (typeof value !== 'string' || !value || value.includes('\0')) fail('INVALID_PATH', 'Supply a local file path.');
  if (process.platform !== 'win32') return;
  // Do not accept UNC/device namespaces, drive-relative names, DOS devices or NTFS streams.
  if (/^[\\/]/.test(value) || /^[a-z]:(?![\\/])/i.test(value) ||
      value.replace(/^[a-z]:/i, '').split(/[\\/]/).some(part => part !== '.' && part !== '..' &&
        (/[\x00-\x1f<>:"|?*]/.test(part) || /[. ]$/.test(part) ||
         /^(?:CON|PRN|AUX|NUL|CONIN\$|CONOUT\$|(?:COM|LPT)[1-9¹²³])(?:\.|$)/i.test(part)))) {
    fail('INVALID_PATH', 'Use a local Windows file path without device names or streams.');
  }
}

function inside(root, path, alias) {
  const rel = relative(root, path);
  if (rel === '..' || rel.startsWith(`..${sep}`) || isAbsolute(rel)) {
    if (alias && alias !== root) return inside(alias, path);
    fail('OUTSIDE_WORKSPACE', 'The .univer file must be inside the selected workspace.');
  }
  return path;
}

function requireExtension(path) {
  if (extname(path).toLowerCase() !== '.univer') fail('INVALID_PATH', 'Expected a file ending in .univer.');
}

function scopedPath(workspace, root, value, existing) {
  checkPath(value);
  requireExtension(value);
  const lexical = inside(workspace, resolve(workspace, value), root);
  const parent = inside(root, realpathSync.native(dirname(lexical)));
  const candidate = join(parent, basename(lexical));
  if (!existing) return candidate;
  const file = inside(root, realpathSync.native(candidate));
  requireExtension(file);
  const stat = statSync(file);
  if (!stat.isFile() || stat.nlink !== 1) fail('INVALID_PATH', 'Choose a regular .univer file, not a device or hard link.');
  return file;
}

function checkDestination(file) {
  for (const suffix of ['', ...sidecars]) {
    if (lstatSync(file + suffix, { throwIfNoEntry: false })) {
      fail('FILE_EXISTS', `Will not overwrite an existing file: ${file + suffix}`);
    }
  }
}

function sourceFormat(file) {
  // Also reject empty/non-SQLite files before SQLite could create auxiliary files.
  const header = Buffer.allocUnsafe(20);
  const fd = openSync(file, 'r');
  try {
    if (readSync(fd, header, 0, header.length, 0) !== header.length || !sqliteMagic.equals(header.subarray(0, 16))) {
      fail('UNSUPPORTED_SCHEMA', 'Not a SQLite .univer document.');
    }
  } finally {
    closeSync(fd);
  }
  for (const suffix of sidecars) {
    const stat = lstatSync(file + suffix, { throwIfNoEntry: false });
    if (stat && (!stat.isFile() || stat.nlink !== 1)) fail('INVALID_PATH', `Unsafe SQLite sidecar: ${file + suffix}`);
    // Never ignore a WAL via immutable=1, copy a live database with fs.copyFile,
    // or let a read-only SQLite open synthesize missing WAL files next to the source.
    if (!stat && (header[18] === 2 || header[19] === 2) && suffix !== '-journal') {
      fail('WAL_SIDECARS_MISSING', 'This WAL-mode document lacks its -wal or -shm file. Use an SQLite backup/export or keep the original writer open, then retry.');
    }
  }
}

function inspect(db, file) {
  const tables = db.prepare("SELECT name, type FROM pragma_table_list WHERE schema = 'main' AND name NOT GLOB 'sqlite_*'").all();
  if (!tables.some(t => t.name === 'collaboration_schema_versions' && t.type === 'table')) {
    fail('UNSUPPORTED_SCHEMA', 'Not a current .univer v3 file (no component version table). No upgrade performed.');
  }
  const records = db.prepare('SELECT component, version FROM collaboration_schema_versions').all();
  const components = new Map(records.map(r => [r.component, r.version]));
  if (records.length !== Object.keys(versions).length || Object.entries(versions).some(([k, v]) => components.get(k) !== v)) {
    fail('UNSUPPORTED_SCHEMA', 'Unsupported .univer component versions; v3 is required. No upgrade performed.');
  }
  if (tables.length !== Object.keys(columns).length || tables.some(t => t.type !== 'table' || !Object.hasOwn(columns, t.name)) ||
      db.prepare("SELECT 1 FROM sqlite_schema WHERE type = 'trigger' LIMIT 1").get()) {
    fail('UNSUPPORTED_SCHEMA', 'Unexpected or missing objects in .univer v3 schema.');
  }
  // Identifiers below come only from the pinned schema, never from the file. Preparing
  // the queries also checks unlisted payload tables without reading snapshots/blobs.
  for (const [table, fields] of Object.entries(columns)) db.prepare(`SELECT ${fields} FROM main.${table} LIMIT 0`);
  const units = db.prepare(`SELECT unit_id AS id, name, type, head_revision AS revision
    FROM collaboration_units WHERE soft_deleted_at_ms IS NULL ORDER BY created_at_ms, unit_id`).all().map(row => {
    const kind = kinds.get(row.type);
    if (!kind) fail('UNSUPPORTED_UNIT', `Unsupported .univer unit type: ${row.type}`);
    return { id: row.id, name: row.name, kind, revision: row.revision };
  });
  const worktrees = db.prepare(`SELECT worktree_id AS id, name, status FROM collaboration_worktrees
    ORDER BY created_at_ms, worktree_id`).all().map(({ id, name, status }) => ({ id, name, status }));
  return { file, version: 3, units, worktrees };
}

async function publish(file, build) {
  checkDestination(file);
  // SQLite never opens a caller-supplied output for writing. Even an empty or dangling
  // destination created by a racing command wins; our failed publication cannot erase it.
  const dir = mkdtempSync(join(dirname(file), '.tern-office-'));
  const staged = join(dir, 'document');
  try {
    const result = await build(staged);
    checkDestination(file);
    try {
      linkSync(staged, file);
    } catch (error) {
      if (error.code === 'EEXIST') fail('FILE_EXISTS', `File already exists: ${file}`);
      // FAT/exFAT do not support hard links. COPYFILE_EXCL still forbids replacement.
      if (!['EPERM', 'ENOTSUP', 'EOPNOTSUPP', 'ENOSYS'].includes(error.code)) throw error;
      copyFileSync(staged, file, constants.COPYFILE_EXCL);
    }
    return result;
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

/** Offline operations on the Apache-licensed upstream SQLite format. Never upgrades a caller's document. */
export async function containerCommand({ op, workspace, file, output }) {
  if (op !== 'new' && op !== 'status' && op !== 'copy') fail('INVALID_OPERATION', 'Expected new, status or copy.');
  checkPath(workspace);
  if (!isAbsolute(workspace)) fail('INVALID_PATH', 'Workspace must be an absolute directory.');
  workspace = resolve(workspace);
  const root = realpathSync.native(workspace);
  if (!statSync(root).isDirectory()) fail('INVALID_PATH', 'Workspace must be a directory.');
  file = scopedPath(workspace, root, file, op !== 'new');
  if (op === 'new') {
    return publish(file, staged => {
      const db = new DatabaseSync(staged);
      try {
        db.exec(`BEGIN; ${createSchema} COMMIT;`);
      } finally {
        db.close();
      }
      return { file, version: 3, units: [], worktrees: [] };
    });
  }
  if (op === 'copy') output = scopedPath(workspace, root, output, false);
  sourceFormat(file);
  const db = new DatabaseSync(file, { readOnly: true, timeout: 5000 });
  try {
    db.exec('PRAGMA trusted_schema = OFF; PRAGMA query_only = ON; BEGIN;');
    // Reading the schema pins the same SQLite snapshot for every query and for backup().
    const summary = inspect(db, op === 'copy' ? output : file);
    if (op === 'status') return summary;
    return await publish(output, async staged => {
      await backup(db, staged);
      // A WAL source may copy its journal-mode header. Publish a standalone file,
      // not an image requiring missing sidecars. Only modify the private backup.
      const copy = new DatabaseSync(staged);
      try { copy.exec('PRAGMA journal_mode = DELETE'); } finally { copy.close(); }
      return summary;
    });
  } finally {
    db.close();
  }
}
