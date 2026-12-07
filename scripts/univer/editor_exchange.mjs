import { build } from 'esbuild';
import { dirname, resolve } from 'node:path';
import { mkdir } from 'node:fs/promises';

const outfile = resolve(process.argv[2]);
await mkdir(dirname(outfile), { recursive: true });
await build({
  stdin: { contents: `export const { importBuffer, exportToBuffer, configureExchange, ExchangeFormat, FormulaCalculationMode } = require('@univerjs-pro/exchange-node');\nexport const { SaxesParser } = require('saxes');`, resolveDir: process.cwd() },
  outfile, bundle: true, platform: 'node', target: 'node22.19', format: 'esm', minify: true, legalComments: 'eof', sourcemap: false,
  external: ['@univerjs-pro/exchange-node-binding', '@univerjs-pro/engine-formula-rust-binding', '@univerjs-pro/cli-assets'],
  banner: { js: `import { createRequire } from 'node:module'; import { fileURLToPath } from 'node:url'; const require = createRequire(import.meta.url), __filename = fileURLToPath(import.meta.url);` },
});
