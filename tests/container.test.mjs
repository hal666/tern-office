import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { existsSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { test } from 'node:test';
import { containerCommand } from '../runtime/container.mjs';
import { releasedV2, upstreamV3 } from './container-fixtures.mjs';

function sandbox(t) {
  const root = realpathSync.native(mkdtempSync(join(tmpdir(), 'tern-container-')));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  return { root, cmd: (op, file, output) => containerCommand({ op, workspace: root, file, output }) };
}

const scores = { id: 'u-mvz02xak-mo4b6q', name: 'Scores', kind: 'sheet', revision: 2 };
const worktrees = [
  { id: 'wt-mvz02xfd-slmcvp', name: 'merged', status: 'merged' },
  { id: 'wt-mvz02z1b-dk51xp', name: 'draft', status: 'draft' },
];
const hash = value => createHash('sha256').update(value).digest('hex');

function payloads(file) {
  const db = new DatabaseSync(file, { readOnly: true });
  try {
    return [
      db.prepare('SELECT payload_json FROM collaboration_sheet_blocks ORDER BY unit_id, block_id').all(),
      db.prepare('SELECT payload_json FROM collaboration_snapshots ORDER BY unit_id, revision').all(),
      db.prepare('SELECT payload_json FROM collaboration_worktree_changesets ORDER BY worktree_id, unit_id, revision').all(),
      db.prepare('SELECT snapshot_json, sheet_blocks_json FROM collaboration_worktree_unit_seeds ORDER BY worktree_id, unit_id').all(),
    ];
  } finally { db.close(); }
}

test('released Scores file: inspect actual trunk/worktrees, retain payloads on copy', async t => {
  const { root, cmd } = sandbox(t);
  const file = join(root, 'scores.univer');
  const bytes = upstreamV3();
  writeFileSync(file, bytes);
  assert.deepEqual(await cmd('status', file), { version: 3, file, units: [scores], worktrees });
  const output = join(root, 'copy.univer');
  assert.deepEqual(await cmd('copy', file, 'copy.univer'), { version: 3, file: output, units: [scores], worktrees });
  assert.deepEqual(payloads(output), payloads(file));
  assert.deepEqual(readFileSync(file), bytes);
});

test('creates the same table/index schema as the released file migrated by upstream', async t => {
  const { root, cmd } = sandbox(t);
  const file = join(root, 'empty.univer');
  assert.deepEqual(await cmd('new', file), { version: 3, file, units: [], worktrees: [] });
  const built = new DatabaseSync(file, { readOnly: true });
  const fixtureFile = join(root, 'reference.univer');
  writeFileSync(fixtureFile, upstreamV3());
  const reference = new DatabaseSync(fixtureFile, { readOnly: true });
  try {
    const meta = db => db.prepare(`SELECT type, name, tbl_name FROM sqlite_schema
      WHERE name NOT GLOB 'sqlite_*' ORDER BY type, name`).all();
    assert.deepEqual(meta(built), meta(reference));
    const version = db => db.prepare('SELECT * FROM collaboration_schema_versions ORDER BY component').all();
    assert.deepEqual(version(built), version(reference));
    for (const { name, type } of meta(reference)) {
      if (type !== 'table') continue;
      const columns = db => db.prepare('SELECT name, type, pk FROM pragma_table_info(?) ORDER BY name').all(name);
      assert.deepEqual(columns(built), columns(reference), name);
    }
  } finally { reference.close(); built.close(); }
});

test('live WAL: reports committed head revision and all five kinds, excludes deleted and uncommitted rows', async t => {
  const { root, cmd } = sandbox(t);
  const { file } = await cmd('new', 'live.univer');
  const writer = new DatabaseSync(file);
  try {
    writer.exec('PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0; BEGIN');
    const insert = writer.prepare('INSERT INTO collaboration_units VALUES (?, ?, ?, ?, ?, ?, ?)');
    for (const [kind, type] of [['doc',1], ['sheet',2], ['slide',3], ['base',5], ['board',6]]) {
      insert.run(kind, type, kind, type + 7, 'author', type, null);
    }
    insert.run('trashed', 1, 'Deleted', 5, 'author', 0, 123);
    writer.exec('COMMIT; BEGIN');
    insert.run('pending', 1, 'Not committed', 1, 'author', 0, null);
    const expected = [ ['doc',8], ['sheet',9], ['slide',10], ['base',12], ['board',13] ]
      .map(([kind, revision]) => ({ id: kind, name: kind, kind, revision }));
    const status = await cmd('status', file);
    assert.deepEqual(status.units, expected);
    const { file: copy } = await cmd('copy', file, 'wal-copy.univer');
    writer.exec('ROLLBACK; UPDATE collaboration_units SET name = \'Changed\'');
    assert.deepEqual(await cmd('status', copy), { version: 3, file: copy, units: expected, worktrees: [] });
    assert.equal(existsSync(copy + '-wal'), false);
  } finally { writer.close(); }
  // Read-only SQLite would leave a new wal/shm pair beside the now-closed WAL file.
  const before = readdirSync(root);
  await assert.rejects(cmd('status', file), { code: 'WAL_SIDECARS_MISSING' });
  assert.deepEqual(readdirSync(root), before);
});

test('legacy, empty, foreign and incomplete files are never initialized or migrated', async t => {
  const { root, cmd } = sandbox(t);
  const legacy = releasedV2();
  assert.equal(hash(legacy), '43138529e1c34dbe7c947629979d723755a9d702f308c2041714db80f91af9be');
  writeFileSync(join(root, 'legacy.univer'), legacy);
  writeFileSync(join(root, 'empty.univer'), '');
  const foreign = new DatabaseSync(join(root, 'foreign.univer'));
  try { foreign.exec('CREATE TABLE personal_notes(text)'); } finally { foreign.close(); }
  const { file } = await cmd('new', 'partial.univer');
  const partial = new DatabaseSync(file);
  try { partial.exec('DROP TABLE collaboration_snapshots'); } finally { partial.close(); }
  const files = readdirSync(root);
  for (const name of files) {
    const before = readFileSync(join(root, name));
    await assert.rejects(cmd('status', name), { code: 'UNSUPPORTED_SCHEMA' });
    await assert.rejects(cmd('copy', name, 'out.univer'), { code: 'UNSUPPORTED_SCHEMA' });
    assert.deepEqual(readFileSync(join(root, name)), before);
  }
  assert.deepEqual(readdirSync(root), files);
});

test('no clobber for empty destinations, competing creates/copies, or orphan journals', async t => {
  const { root, cmd } = sandbox(t);
  await cmd('new', 'source.univer');
  const file = join(root, 'existing.univer');
  writeFileSync(file, '');
  await assert.rejects(cmd('new', file), { code: 'FILE_EXISTS' });
  await assert.rejects(cmd('copy', 'source.univer', file), { code: 'FILE_EXISTS' });
  assert.equal(readFileSync(file).length, 0);
  const writers = await Promise.allSettled([cmd('copy', 'source.univer', 'race.univer'), cmd('new', 'race.univer')]);
  assert.equal(writers.filter(result => result.status === 'fulfilled').length, 1);
  assert.equal(writers.find(result => result.status === 'rejected').reason.code, 'FILE_EXISTS');
  await cmd('status', 'race.univer');
  writeFileSync(join(root, 'stale.univer-journal'), 'belongs to an earlier file');
  await assert.rejects(cmd('new', 'stale.univer'), { code: 'FILE_EXISTS' });
  assert.equal(existsSync(join(root, 'stale.univer')), false);
});

test('paths cannot leave the workspace through relative names, junctions or output paths', async t => {
  const { root, cmd } = sandbox(t);
  const other = sandbox(t);
  await other.cmd('new', 'outside.univer');
  await cmd('new', 'source.univer');
  symlinkSync(other.root, join(root, 'elsewhere'), 'junction');
  await assert.rejects(cmd('status', join(root, 'elsewhere', 'outside.univer')), { code: 'OUTSIDE_WORKSPACE' });
  await assert.rejects(cmd('new', '../escaping.univer'), { code: 'OUTSIDE_WORKSPACE' });
  await assert.rejects(cmd('copy', 'source.univer', 'elsewhere/copy.univer'), { code: 'OUTSIDE_WORKSPACE' });
  await assert.rejects(cmd('new', 'wrong.db'), { code: 'INVALID_PATH' });
  if (process.platform === 'win32') await assert.rejects(cmd('new', 'source.univer:hidden.univer'), { code: 'INVALID_PATH' });
});
