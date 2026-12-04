import { timingSafeEqual } from 'node:crypto'

function equal(a, b) {
  if (typeof a !== 'string' || a.length !== b.length) return false
  const value = Buffer.from(a)
  const expected = Buffer.from(b)
  return value.length === expected.length && timingSafeEqual(value, expected)
}

// Node SDK WebSocket and snapshot clients cannot set host-proxy credentials. They receive
// a separate, random, single-file route capability; never put it in a public Viewer URL.
export function createGatewayGuard({ file, token, workerKey, license }) {
  if (!file || !/^[\w-]{43}$/.test(token ?? '') || !/^[\w-]{43}$/.test(workerKey ?? '')) {
    throw new Error('Missing trusted gateway launch scope')
  }
  const fileKey = Buffer.from(file).toString('base64url')
  function authorize(req) {
    const { headers, socket, url } = req
    if (headers.host !== `127.0.0.1:${socket.localPort}` || !url?.startsWith('/') ||
        url.startsWith('//') || url.includes('\\') || socket.remoteAddress !== '127.0.0.1') return false
    // HTTP and WS from the validated host proxy carry the host bearer. Worker-only paths
    // cannot be used by browser scripts, even if a diagnostic discloses one to the user.
    const host = equal(headers.authorization, `Bearer ${token}`)
    const path = url.split('?', 1)[0]
    if (path.split('/').some(p => /^(?:\.|%2e){1,2}$/i.test(p)) || path.includes('#')) return false
    if (path === '/' || path === '/univer-viewer' || path.startsWith('/univer-viewer/')) {
      if (!host || !['GET', 'HEAD'].includes(req.method)) return false
      if (path.split('/').some(p => p === '..' || p === '.') || /%2f|%5c|%2e/i.test(path)) return false
      // Do not let the upstream static mount alias arbitrary API paths under /univer-viewer/.
      return !/^\/univer-viewer\/+uf(?:\/|$)/.test(path)
    }
    const match = /^\/uf\/([\w-]+)(?=\/|\?|$)/.exec(url)
    if (!match) return false
    if (!host) {
      if (!equal(match[1], workerKey) || headers.origin !== undefined || headers['sec-fetch-site'] !== undefined || headers.referer !== undefined) return false
      req.url = '/uf/' + fileKey + url.slice(match[0].length)
    } else if (match[1] !== fileKey) return false
    delete headers.authorization
    return true
  }
  return {
    authorize,
    http(listener) {
      return (req, res) => {
        if (!authorize(req)) { res.writeHead(403, { 'cache-control': 'no-store' }); res.end(); return }
        if (req.url.split('?', 1)[0] === '/univer-viewer/tern-license.js') {
          res.writeHead(200, { 'content-type': 'text/javascript; charset=utf-8', 'cache-control': 'no-store', 'x-content-type-options': 'nosniff' })
          res.end(req.method === 'HEAD' ? undefined : 'globalThis.__ternOfficeLicense=' + JSON.stringify(license ?? null) + ';')
          return
        }
        listener(req, res)
      }
    }
  }
}

export function gatewayGuardFromEnvironment(env) {
  return createGatewayGuard({ file: env.TERN_GATEWAY_FILE, token: env.TERN_GATEWAY_TOKEN,
    workerKey: env.TERN_GATEWAY_WORKER_KEY, license: env.UNIVER_LICENSE })
}
