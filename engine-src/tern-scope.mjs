import { AsyncLocalStorage } from 'node:async_hooks'

export const officeCall = new AsyncLocalStorage()
export function currentScope() {
  const scope = officeCall.getStore()
  if (!scope?.file) throw new Error('File-scoped Gateway required')
  return scope
}

// Chromium, registry tooling and user JS must not inherit the server key by accident.
// Node workers that actually initialize Exchange receive it explicitly below.
export function systemEnvironment(env = process.env) {
  const names = ['PATH', 'SystemRoot', 'WINDIR', 'COMSPEC', 'PATHEXT', 'USERPROFILE', 'HOME',
    'TMP', 'TEMP', 'TMPDIR', 'LOCALAPPDATA', 'APPDATA', 'ProgramFiles', 'ProgramFiles(x86)', 'LANG', 'LC_ALL']
  return Object.fromEntries(names.filter(k => env[k] !== undefined).map(k => [k, env[k]]))
}

export function nodeEnvironment(env = process.env) {
  const child = systemEnvironment(env)
  for (const k of ['UNIVER_LICENSE', 'UNIVER_LICENSE_KEY']) if (env[k]) child[k] = env[k]
  return child
}

export function univerLicense(env) { return env.UNIVER_LICENSE || undefined }

export function univerServerCredentials(env) {
  const license = univerLicense(env)
  const licenseKey = env.UNIVER_LICENSE_KEY || undefined
  if (Boolean(license) !== Boolean(licenseKey)) throw new Error('Configure both UNIVER_LICENSE and UNIVER_LICENSE_KEY, or neither for SDK evaluation')
  return license ? { license, licenseKey } : {}
}
