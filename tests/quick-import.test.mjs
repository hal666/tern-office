import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtemp, mkdir, copyFile, readFile, writeFile, readdir, rm } from 'node:fs/promises';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { dispatch } from '../runtime/host.mjs';

const engine = process.env.TERN_OFFICE_TEST_ENGINE;
async function scope(t) {
  const base = await mkdtemp(join(tmpdir(), 'tern-import-test-'));
  t.after(() => rm(base, { recursive: true, force: true }));
  const workspace = join(base, '文件'); await mkdir(workspace);
  const run = (op, file) => dispatch({ op, file, workspace, dataDir: join(base, 'data') });
  return { workspace, run };
}
test('quick import rejects legacy input and never replaces a pre-existing workspace', async t => {
  const { workspace, run } = await scope(t);
  const doc = join(workspace, '旧版.doc'); await writeFile(doc, 'plain text');
  await assert.rejects(run('quick-import', doc), /\.docx/);
  const modern = join(workspace, '同名.xlsx'); await writeFile(modern, 'source');
  const target = modern + '.univer'; await writeFile(target, 'existing workspace');
  await assert.rejects(run('quick-import', modern), { code: 'OUTPUT_EXISTS' });
  assert.equal(await readFile(target, 'utf8'), 'existing workspace');
  assert.equal(await readFile(modern, 'utf8'), 'source');
});
test('real Office import keeps original bytes, publishes only a draft and cleans failed staging', { skip: !engine }, async t => {
  const previous = process.env.TERN_OFFICE_ENGINE_DIR;
  process.env.TERN_OFFICE_ENGINE_DIR = engine;
  t.after(() => { if (previous === undefined) delete process.env.TERN_OFFICE_ENGINE_DIR; else process.env.TERN_OFFICE_ENGINE_DIR = previous; });
  const { workspace, run } = await scope(t);
  for (const ext of ['docx', 'xlsx']) {
    const f = join(workspace, `输入.${ext}`), fixture = new URL(`./fixtures/sample.${ext}`, import.meta.url);
    await copyFile(fixture, f);
    const { file, worktreeId } = await run('quick-import', f);
    assert.deepEqual(await readFile(f), await readFile(fixture));
    const state = await run('status', file);
    assert.deepEqual(state.units, []);
    assert.equal(state.worktrees.find(w => w.id === worktreeId)?.status, 'draft');
  }
  const bad = join(workspace, '损坏.xlsx'); await writeFile(bad, 'not OOXML');
  await assert.rejects(run('quick-import', bad));
  const entries = await readdir(workspace);
  assert.ok(!entries.some(n => n.startsWith('.tern-import-') || n === '损坏.xlsx.univer'));
  assert.equal(await readFile(bad, 'utf8'), 'not OOXML');
});
