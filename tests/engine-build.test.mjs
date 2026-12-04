import assert from 'node:assert/strict'
import { randomBytes } from 'node:crypto'
import { mkdtemp, rm, writeFile } from 'node:fs/promises'
import http from 'node:http'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import test from 'node:test'
import { pathToFileURL } from 'node:url'
import { createGatewayGuard } from '../engine-src/gateway-guard.mjs'

const opaque = () => randomBytes(32).toString('base64url')

test('only the host or the single-file worker can reach protected Gateway routes', async t => {
  const token = opaque(), workerKey = opaque(), file = resolve('selected.univer')
  const guard = createGatewayGuard({ file, token, workerKey })
  const server = http.createServer(guard.http((req, res) => res.end(req.url)))
  await new Promise((done, reject) => server.once('error', reject).listen(0, '127.0.0.1', done))
  t.after(() => new Promise(done => server.close(done)))
  const origin = `http://127.0.0.1:${server.address().port}`
  const allowed = `/uf/${Buffer.from(file).toString('base64url')}/units`
  const privateRoute = `/uf/${workerKey}/units`
  const host = { authorization: `Bearer ${token}` }
  for (const [url, headers] of [[allowed, {}], ['/univer-viewer/tern-license.js', {}], [privateRoute, { origin: 'https://other.example' }], [privateRoute, { 'sec-fetch-site': 'cross-site' }], ['/uf/b3RoZXI/units', host]]) {
    assert.equal((await fetch(origin + url, { headers })).status, 403)
  }
  assert.equal(await (await fetch(origin + allowed, { headers: host })).text(), allowed)
  assert.equal(await (await fetch(origin + privateRoute)).text(), allowed)
})

const engine = process.env.TERN_OFFICE_TEST_ENGINE
test('a real SDK process creates and addresses only its selected container', { skip: !engine }, async () => {
  const { createOfficeService } = await import(pathToFileURL(join(engine, 'lib/tern-provider.mjs')))
  const workspace = await mkdtemp(join(tmpdir(), 'tern-provider-test-'))
  const file = join(workspace, 'chosen.univer'), other = join(workspace, 'other.univer')
  const service = await createOfficeService({ workspace, dataDir: workspace, file })
  try {
    assert.equal((await service.newFile({ file })).ok, true)
    const state = await service.fileState({ file })
    assert.equal(state.gatewayRunning, true)
    const actual = await fetch(new URL(state.viewerUrl, state.gateway), { headers: service.gatewayHeaders })
    assert.match(await actual.text(), /\/univer-viewer\/assets\//)
    const inaccessible = await fetch(new URL(state.viewerUrl, state.gateway))
    assert.equal(inaccessible.status, 403)
    const escaped = await fetch(`${state.gateway}/uf/${Buffer.from(other).toString('base64url')}`, { method: 'POST', headers: service.gatewayHeaders })
    assert.equal(escaped.status, 403)
    await assert.rejects(service.newFile({ file: other }), { code: 'SESSION_SCOPE_DENIED' })
    const created = await service.worktree({ action: 'create', file, name: 'Scoped draft' })
    const status = await service.status({ file })
    assert.equal(status.result.worktrees.find(w => w.worktreeId === created.result.worktreeId)?.name, 'Scoped draft')
    const source = join(workspace, 'cell.csv')
    await writeFile(source, 'engineProbe,second\n')
    const worktreeId = created.result.worktreeId
    const imported = await service.importUnitContent({ file, source, worktreeId, name: 'Imported' })
    const inspection = await service.inspectUnitContent({ file, worktreeId, unitId: imported.result.unitId, range: 'A1' })
    assert.deepEqual(inspection.result.ranges[0].displayValues, [['engineProbe']])
    if (process.env.TERN_OFFICE_TRUSTED_CODE !== '1') await assert.rejects(service.executeUnitContent({ file }), { code: 'TRUSTED_CODE_REQUIRED' })
  } finally {
    await service.dispose()
    await rm(workspace, { recursive: true, force: true })
  }
})
