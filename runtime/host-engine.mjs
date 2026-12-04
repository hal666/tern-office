// Only expose a short, credential-free message to the native pane or browser.
export function errorResult(error) {
  let message = typeof error?.message === 'string' ? error.message : 'Operation failed.';
  for (const name of ['UNIVER_LICENSE','UNIVER_LICENSE_KEY']) {
    const value = process.env[name]; if (value) message = message.replaceAll(value,'[redacted]');
  }
  return {ok:false,code:/^[A-Z][A-Z0-9_]{0,79}$/.test(error?.code) ? error.code : 'OFFICE_ERROR',
    error:message.replace(/\bBearer\s+[^\s"']+/gi,'Bearer [redacted]').split(/\r?\n/,1)[0].slice(0,1024)};
}
