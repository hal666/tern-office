import { randomBytes } from 'node:crypto'
import { stat, realpath } from 'node:fs/promises'
import { isAbsolute, join } from 'node:path'
import { GatewayUniverService } from './host/provider/gateway-univer-service.ts'
import { resolveNewUniverPath, resolveReadableUniverPath } from './host/service/workspace.ts'
import { UniverError } from './host/service/errors.ts'
import { officeCall } from './tern-scope.mjs'

const methods = [ 'fileState', 'worktreeAction', 'newFile', 'status', 'worktree', 'unit',
  'inspectUnitContent', 'executeUnitContent', 'importUnitContent', 'exportUnitContent',
  'lintUnitLayout', 'screenshotUnit', 'printUnitPdf', 'compileSvg', 'apiReference', 'resources' ] as const

export async function createOfficeService({ workspace, dataDir, file }: { workspace: string; dataDir: string; file?: string }) {
  if (!isAbsolute(workspace) || !isAbsolute(dataDir)) throw new TypeError('Expected absolute workspace and dataDir')
  workspace = await realpath(workspace)
  if (!(await stat(workspace)).isDirectory()) throw new Error('Workspace must be a directory')
  const bound = file === undefined ? undefined : (await resolveNewUniverPath(workspace, file)).path
  const token = randomBytes(32).toString('base64url')
  const instances = new Map()
  let disposed = false
  function instance(file?: string) {
    if (disposed) throw new UniverError('Service was disposed', 'SERVICE_DISPOSED')
    let entry = instances.get(file)
    if (!entry) {
      const scope = { workspace, file, token, workerKey: randomBytes(32).toString('base64url') }
      const service = new GatewayUniverService({
        autoStartGateway: true, gatewayPort: 0, gatewayStartupTimeoutMs: 30_000,
        gatewayRequestTimeoutMs: 3_000, gatewayMutationTimeoutMs: 60_000, unitContentOperationTimeoutMs: 120_000,
        unitContentRuntimeMaxEntries: 50, unitContentRuntimeIdleTtlMs: 300_000, unitContentCommitTimeoutMs: 5_000,
        screenshotMaxPages: 30, screenshotMaxPixels: 16_777_216, stateCacheTtlMs: 1_000, unitCacheTtlMs: 5_000,
        resourceCacheRoot: join(dataDir, 'resources'), resourceDownloadTimeoutMs: 15_000,
      })
      entry = { service, scope }
      instances.set(file, entry)
    }
    return entry
  }
  function call(file: string | undefined, method: string, ...args: unknown[]) {
    const { service, scope } = instance(file)
    return officeCall.run(scope, () => service[method](...args))
  }
  const operations = Object.fromEntries(methods.map(method => [method, async (req: Record<string, unknown>, signal?: AbortSignal) => {
    if (method === 'executeUnitContent' && process.env.TERN_OFFICE_TRUSTED_CODE !== '1') {
      throw new UniverError('Facade programs run locally, not in a security sandbox. Trusted operators must set TERN_OFFICE_TRUSTED_CODE=1 to enable them.', 'TRUSTED_CODE_REQUIRED')
    }
    if (method === 'resources' || method === 'apiReference') return call(bound, method, { ...req, outputWorkspace: workspace }, signal)
    const resolveFile = method === 'newFile' ? resolveNewUniverPath : resolveReadableUniverPath
    const requested = req.file ?? bound
    if (typeof requested !== 'string') throw new UniverError('Select a .univer file', 'INVALID_FILE_PATH')
    const selected = (await resolveFile(workspace, requested)).path
    if (bound !== undefined && selected !== bound) throw new UniverError('File not in this session', 'SESSION_SCOPE_DENIED')
    return call(selected, method, { ...req, file: selected, workspace, sourceWorkspace: workspace, outputWorkspace: workspace }, signal)
  }]))
  return Object.freeze({ ...operations, gatewayHeaders: Object.freeze({ authorization: `Bearer ${token}` }),
    gatewayStatus: () => call(bound, 'gatewayStatus'), unitContentStatus: () => call(bound, 'unitContentStatus'),
    ensureGateway: () => bound === undefined ? Promise.resolve({ ok: false, reason: 'Select a .univer file first' }) : call(bound, 'ensureGateway'),
    async dispose() {
      disposed = true
      const pending = [...instances.values()].map(({ service, scope }) => officeCall.run(scope, () => service.dispose()))
      instances.clear()
      await Promise.all(pending)
    },
  })
}
