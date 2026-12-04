"""Host boundary replacements applied only to the verified, disposable source tree."""
import shutil
from pathlib import Path

ADAPTER = Path(__file__).resolve().parents[2] / 'engine-src'


def adapt(root):
    def rewrite(name, *subs):
        file = root / name
        text = file.read_text(encoding='utf-8')
        for before, after in subs:
            if before not in text:
                raise ValueError(f'Source adapter anchor missing in {name}: {before[:60]}')
            text = text.replace(before, after)
        file.write_text(text, encoding='utf-8')

    def cut(name, start, end, replacement=''):
        source = (root / name).read_text(encoding='utf-8')
        rewrite(name, (source[source.index(start):source.index(end, source.index(start))], replacement))

    for name in ['tern-provider.ts', 'tern-scope.mjs', 'gateway-guard.mjs']:
        shutil.copyfile(ADAPTER / name, root / 'src' / name)
    (root / 'src/host/service/errors.ts').write_text('''export class UniverError extends Error {
  constructor(message: string, readonly code: string, options?: ErrorOptions) { super(message, options); this.name = 'UniverError' }
}
''', encoding='utf-8')
    # A Tern request has exactly one canonical local workspace, never a DSH policy.
    space = 'src/host/service/workspace.ts'
    rewrite(space, ("import { writableRoots } from '@deepseek-ai/dsh-sandbox'", 'type FileScope = string'),
            ("import type { FileScope } from './session-file-scope.ts'\n", ''),
            ('scopeCwd(scope)', 'scope'), ('scopeCwd(resolved.workspace)', 'resolved.workspace'))
    cut(space, '  const authorized =\n', '  if (!allowed(', '  const authorized = workspacePath(workspace)\n')
    cut(space, 'export function canReadPath', 'function contains', '''export function canReadPath(scope: FileScope, canonical: string): boolean {
  if (!contains(scope, canonical)) return false
  const entry = statSync(canonical, {throwIfNoEntry:false})
  return !entry || entry.isDirectory() || (entry.isFile() && entry.nlink === 1)
}
export const canWritePath = canReadPath

''')
    provider = 'src/host/provider/gateway-univer-service.ts'
    rewrite(provider, ("import type { Context } from '@deepseek-ai/cordis'\n", ''),
            ("import { UniverService } from '../service/univer-service.ts'\n", ''),
            (' extends UniverService', ''), ('    ctx: Context,\n', ''), ('    super(ctx)\n', ''),
            ("    ctx.effect(() => async () => this.dispose(), 'univer: Gateway supervisor')\n", ''))
    # Keep all actual control, content, comparison, and rendering operations from upstream.
    # All Node callers in this process use the host bearer. Third-party workers instead
    # receive a separate single-file key in their existing protocol; no network monkeypatch.
    rewrite('src/host/adapters/gateway/worktree-api.ts', ("'dsh-agent'", "'tern-office'"), ("'DSH agent worktree'", "'Tern Office draft'"))
    # SQLite opens its own journal paths. Recheck file type/link count inside the process
    # owning the SQLite connection as well as at host preflight.
    manager = 'src/gateway-app/univerfile-manager.ts'
    rewrite(manager, ('    this._assertWithinAllowedRoot(normalized)', """    for (const suffix of ['', '-journal', '-wal', '-shm']) {
      const entry = lstatSync(normalized + suffix, { throwIfNoEntry: false })
      if (entry && (!entry.isFile() || entry.nlink !== 1 || (suffix && !existsSync(normalized)))) {
        throw new UniverfileError('Unsafe SQLite file or sidecar')
      }
    }
    this._assertWithinAllowedRoot(normalized)"""))
    # The interactive Gateway must not upgrade a legacy file behind the operator's back.
    # Validate the actual open handle, not a different file opened by path at preflight.
    detect = 'packages/univerfile-sqlite/src/upgrade/detect.ts'
    rewrite(detect, ('detectUniverfileSQLiteFormat(filename: string)', 'detectUniverfileSQLiteFormat(filename: string | DatabaseSync)'),
            ('database = openReadOnlyDatabase(filename)', "database = typeof filename === 'string' ? openReadOnlyDatabase(filename) : filename"),
            ('    database?.close()', "    if (typeof filename === 'string') database?.close()"))
    opened = 'packages/univerfile-sqlite/src/open.ts'
    rewrite(opened, ("import { existsSync, unlinkSync }", "import { closeSync, existsSync, openSync, unlinkSync }"),
            ("import { upgradeUniverfileSQLite, type UniverfileUpgradeOutcome }", "import { detectUniverfileSQLiteFormat } from './upgrade/detect.ts'\nimport type { UniverfileUpgradeOutcome }"),
            ('return assemble(path, upgradeUniverfileSQLite(path), false)', "return assemble(path, { status: 'unchanged', format: 'v3' }, false)"),
            ('    if (install) installSchema(connection.database)', """    if (install) installSchema(connection.database)
    else if (detectUniverfileSQLiteFormat(connection.database) !== 'v3') {
      throw new UniverfileError('UNSUPPORTED_SCHEMA', 'Open a current-format v3 .univer file; implicit upgrades are disabled.')
    }"""),
            ("  if (path !== MEMORY && existsSync(path)) {\n    throw new UniverfileError('FILE_EXISTS', `.univer file already exists: ${path}`)\n  }", """  if (path !== MEMORY) {
    try { closeSync(openSync(path, 'wx', 0o600)) } catch (cause) {
      if (cause.code === 'EEXIST') throw new UniverfileError('FILE_EXISTS', 'File already exists')
      throw cause
    }
  }"""))
    client = 'src/host/adapters/gateway/client.ts'
    rewrite(client, ('import { UniverError }', "import { currentScope } from '../../../tern-scope.mjs'\nimport { UniverError }"),
            ("...(body === undefined\n          ? {}\n          : { headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) }),", "headers: { authorization: `Bearer ${currentScope().token}`, ...(body === undefined ? {} : { 'content-type': 'application/json' }) },\n        ...(body === undefined ? {} : { body: JSON.stringify(body) }),\n        redirect: 'error',"))
    rewrite('src/host/provider/unit-content-operations.ts', ('import { isAbsolute', "import { currentScope } from '../../tern-scope.mjs'\nimport { isAbsolute"), ('fileKey: fileKeyOf(filePath)', 'fileKey: currentScope().workerKey'), ('GatewayFileApi, fileKeyOf', 'GatewayFileApi'))
    rewrite('src/host/provider/render-source-operations.ts', ('import type { ScreenshotImageAssetResolver }', "import { currentScope } from '../../tern-scope.mjs'\nimport type { ScreenshotImageAssetResolver }"), ('{ signal })', "{ signal, redirect: 'error', headers: { authorization: `Bearer ${currentScope().token}` } })"))
    rewrite('src/host/artifacts/paths.ts', ("'../../node_modules/'", "'../node_modules/'"))
    launch = 'src/host/processes/gateway/launcher.ts'
    rewrite(launch, ("import { spawnEnvironment } from '../spawn-env.ts'", "import { currentScope, nodeEnvironment } from '../../../tern-scope.mjs'"), ("import { delimiter } from 'node:path'\n", ''), ('env: spawnEnvironment(env)', 'env'))
    cut(launch, '  const inherited =', '  return {', '''  const {file, workspace, token, workerKey} = currentScope()
  const env = { ...nodeEnvironment(), UNIVER_COLLAB_GATEWAY_PORT: String(port),
    UNIVER_VIEW_ASSETS_ROOT: VIEWER_ROOT, NODE_PATH: PLUGIN_NODE_MODULES,
    UNIVER_ALLOWED_ROOT: workspace, TERN_GATEWAY_FILE: file, TERN_GATEWAY_TOKEN: token, TERN_GATEWAY_WORKER_KEY: workerKey }
''')
    process_file = 'src/host/processes/gateway/gateway-process.ts'
    rewrite(process_file, ('readonly origin: string', 'origin: string'), ('message.port !== this.port', "typeof message.port !== 'number' || !Number.isInteger(message.port) || message.port < 1 || message.port > 65535 || (this.port !== 0 && message.port !== this.port)"), ('        if (await this.healthy', '        this.origin = `http://127.0.0.1:${message.port}`\n        if (await this.healthy'), ("    if (this.child.exitCode === null && this.child.signalCode === null) this.child.kill('SIGTERM')", "    if (this.child.connected) this.child.disconnect()"), ("      if (process.env.UNIVER_DSH_GATEWAY_DEBUG === '1') process.stderr.write(chunk)\n", ''))
    # With an explicitly disconnected IPC channel node:child_process on Windows can emit
    # `exit` without `close`. The lifetime we own is the process, not the stderr pipe.
    rewrite(process_file, ("new Promise((resolve) => this.child.once('close', () => resolve()))", """new Promise((resolve) => {
      this.child.once('exit', () => resolve())
      this.child.once('error', () => { if (this.child.pid === undefined) resolve() })
    })"""))
    rewrite('src/host/processes/gateway/protocol.ts', ('/** Probe', "import { currentScope } from '../../../tern-scope.mjs'\n/** Probe"), ('{ signal: AbortSignal.timeout(timeoutMs) }', "{ signal: AbortSignal.timeout(timeoutMs), redirect: 'error', headers: { authorization: `Bearer ${currentScope().token}` } }"))
    entry = 'src/gateway-app/gateway-entry.ts'
    rewrite(entry, ('[dsh-univer-gateway]', '[tern-office-gateway]'), ('  const port = Number', "  if (!process.send || !process.env.UNIVER_ALLOWED_ROOT || !process.env.TERN_GATEWAY_FILE) throw new Error('Launch through the Tern provider')\n  const port = Number"))
    server = 'src/gateway-app/server.ts'
    rewrite(server, ("import { univerServerCredentials } from '../shared/univer-license.js'", "import { univerServerCredentials } from '../tern-scope.mjs'\nimport { gatewayGuardFromEnvironment } from '../gateway-guard.mjs'"),
            ('  await configureExchange(univerServerCredentials(process.env))', '  const credentials = univerServerCredentials(process.env)\n  if (credentials.license) await configureExchange(credentials)\n  const guard = gatewayGuardFromEnvironment(process.env)'), ('    createGatewayRequestListener(apiRequestListener, options.viewAssetsRoot)', '    guard.http(createGatewayRequestListener(apiRequestListener, options.viewAssetsRoot))'), ('attachGatewayWebSockets(httpServer, manager)', 'attachGatewayWebSockets(httpServer, manager, { authorize: guard.authorize })'))
    rewrite('src/gateway-app/transport/ws.ts', ('  readonly eventsHeartbeatMs?: number', '  readonly authorize: (req: IncomingMessage) => boolean\n  readonly eventsHeartbeatMs?: number'), ('options: AttachGatewayWebSocketsOptions = {}', 'options: AttachGatewayWebSocketsOptions'), ('    const resolved = resolveUpgrade', '    if (!options.authorize(req)) { socket.destroy(); return }\n    const resolved = resolveUpgrade'))
    rewrite('src/gateway-app/univerfile-manager.ts', ('    this._assertWithinAllowedRoot(normalized)', "    if (normalized !== process.env.TERN_GATEWAY_FILE) throw new UniverfileError('File not authorized for this Gateway')\n    this._assertWithinAllowedRoot(normalized)"), ('existsSync, mkdirSync, realpathSync', 'existsSync, lstatSync, mkdirSync, realpathSync'), ('    } catch {\n      const parent = dirname(current)', "    } catch (error) {\n      if (!['ENOENT', 'ENOTDIR'].includes(error.code) || lstatSync(current, {throwIfNoEntry:false})?.isSymbolicLink()) throw error\n      const parent = dirname(current)"))
    http = 'src/gateway-app/transport/http.ts'
    cut(http, '    applyCors(req, res)', '    void dispatch')
    cut(http, 'function applyCors(', 'async function dispatch')
    rewrite(http, ("new URL(\n          url.pathname.replace(/\\/sign-url$/u, '/content'),\n          `http://${req.headers.host ?? 'localhost'}`\n        ).href", "url.pathname.replace(/\\/sign-url$/u, '/content')"))
    rewrite('src/gateway-app/gateway-file-runtime.ts', ("../shared/univer-license.js", '../tern-scope.mjs'))
    w = 'src/host/adapters/unit-content/worker.ts'
    rewrite(w, ("import { delimiter } from 'node:path'\n", ''), ("import { spawnEnvironment } from '../../processes/spawn-env.ts'", "import { nodeEnvironment } from '../../../tern-scope.mjs'"))
    cut(w, '  const env = Object.fromEntries(', '  return spawnEnvironment(env)', '')
    rewrite(w, ('return spawnEnvironment(env)', 'return { ...nodeEnvironment(), NODE_PATH: PLUGIN_NODE_MODULES }'))
    # Pooled headless Facade workers require the client license only. They do not perform
    # Exchange. Keep the private verification key out of even explicitly trusted user code.
    rewrite('src/host/adapters/unit-content/runtime-pool.ts', ('env: unitContentWorkerEnvironment(),',
            "env: { ...unitContentWorkerEnvironment(), UNIVER_LICENSE_KEY: '' },"))
    rewrite('src/workers/unit-content/entry.ts', ('../../shared/univer-license.ts', '../../tern-scope.mjs'), ('  await configureExchange(univerServerCredentials(process.env))', '  const credentials = univerServerCredentials(process.env)\n  if (credentials.license) await configureExchange(credentials)'))
    rewrite('src/workers/unit-content/runtime/content-runtime.ts', ('../../../shared/univer-license.ts', '../../../tern-scope.mjs'))
    rewrite('src/host/provider/render-operations.ts', ("import { univerLicense } from '../../shared/univer-license.ts'", "import { systemEnvironment, univerLicense } from '../../tern-scope.mjs'"), ('env: process.env,', 'env: systemEnvironment(),'))
    rewrite('src/host/provider/render-browser.ts', ("import { spawnEnvironment } from '../processes/spawn-env.ts'", "import { systemEnvironment } from '../../tern-scope.mjs'"), ('env: spawnEnvironment()', 'env: systemEnvironment()'), ('puppeteer.launch(options)', 'puppeteer.launch({ ...options, env: systemEnvironment() })'), ('puppeteer.launch({ ...options, userDataDir })', 'puppeteer.launch({ ...options, userDataDir, env: systemEnvironment() })'))
    preset = 'src/viewer-support/render-preset/index.ts'
    rewrite(preset, ("import { TEST_LICENSE } from './license.js'\n\nexport { TEST_LICENSE }", "export function browserLicense(): string | undefined { return globalThis.__ternOfficeLicense ?? undefined }"), ('license: string', 'license: string | undefined'))
    rewrite('src/viewer-app/core/create-collab-web-comparison-univer.ts', ('renderPreset.TEST_LICENSE', 'renderPreset.browserLicense()'))
    rewrite('src/viewer-app/core/viewer.ts', ('import { TEST_LICENSE,', 'import { browserLicense,'), ('license: TEST_LICENSE', 'license: browserLicense()'), ('isFloatingPreview, isProxyServedViewer,', 'isFloatingPreview,'), ('''  if (isProxyServedViewer()) {
    // The comb WebSocket dials the DSH same-origin tunnel; every HTTP /uf URL is already proxied.
    urls.collabWebSocketUrl = resolveWebSocketUrl(urls.collabWebSocketUrl)
  }''', '  urls.collabWebSocketUrl = resolveWebSocketUrl(urls.collabWebSocketUrl)'))
    rewrite('src/render-machine/main.ts', ('TEST_LICENSE, ', ''), ('license: license ?? TEST_LICENSE', 'license'))
    # No compiled-in browser license, no key in URL or HTML. A non-module blocking script
    # is served by the authenticated Gateway with no-store before Vite starts the application.
    rewrite('src/viewer-app/index.html', ('    <title>Univer</title>', '    <script src="/univer-viewer/tern-license.js"></script>\n    <title>Univer</title>'))
    rewrite('src/viewer-app/main.tsx', ("import { initializeDesktopTransport } from './core/desktop-transport.ts'\n", ''), ('  await initializeDesktopTransport()\n', ''))
    cfg = 'src/viewer-app/core/config.ts'
    cut(cfg, 'import { VIEWER_BASE', '/** Server origin')
    cut(cfg, '/**\n * True when this document', '/** Gateway file endpoint', '''export function resolveWebSocketUrl(url: string): string {
  const target = new URL(url, location.origin)
  const ws = new URL(location.origin)
  ws.protocol = location.protocol === 'https:' ? 'wss:' : 'ws:'
  ws.pathname = target.pathname; ws.search = target.search
  return ws.href
}

''')
    # Run the genuine upstream esbuild/Vite recipes, dropping only the DSH host, host peers,
    # telemetry & DSH client targets. Preserve upstream aliases and linked-CSS ordering check.
    build = 'scripts/build.mjs'
    cut(build, '  // DSH host peers (provided', '  // Large / binary packages')
    cut(build, '  // The DSH client runtime', "if (target === 'all' || target === 'worker')", '}\n\n')
    rewrite(build, ("['src/host/index.ts']", "['src/tern-provider.ts']"), ("outfile: 'lib/index.js'", "outfile: 'lib/tern-provider.mjs'"), ('...createEmbedUiMenuSchemaAliases(renderRoot)', "...createEmbedUiMenuSchemaAliases(resolve('src/viewer-app'))"), ("legalComments: 'none'", "legalComments: 'eof'"))
