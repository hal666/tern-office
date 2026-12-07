import { existsSync } from 'node:fs';
import { readFile, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { build } from 'vite';

const root = resolve('editor-src'), sets = JSON.parse(await readFile(resolve(root, 'features.json'), 'utf8'));
for (const kind of ['doc', 'sheet']) {
  const imports = [], locales = [], plugins = [];
  for (const [name, plugin] of Object.entries({ ...sets.shared, ...sets[kind] })) {
    const lib = resolve('node_modules', name, 'lib');
    if (existsSync(resolve(lib, 'index.css'))) imports.push(`import '${name}/lib/index.css'`);
    if (existsSync(resolve(lib, 'es/locale/zh-CN.js'))) { const l = 'locale' + locales.length; imports.push(`import ${l} from '${name}/locale/zh-CN'`); locales.push(l); }
    if (plugin) { imports.push(`import { ${plugin} } from '${name}'`); plugins.push(`['${name}', ${plugin}]`); }
  }
  if (kind === 'doc') {
    imports.push(`import { UniverDocsLayoutWorkerPlugin } from '@univerjs/docs'`, `import WordLayoutWorker from './word-layout.worker.js?worker'`, `import { bindWordInteraction } from './word-interaction.js'`);
    plugins.push(`['@univerjs/docs', UniverDocsLayoutWorkerPlugin, { workerFactory: () => new WordLayoutWorker() }]`);
  }
  imports.push(...(kind === 'doc' ? ['docs'] : ['docs', 'sheets', 'sheets-ui']).map(n => `import '@univerjs/${n}/facade'`), `import { mount } from './unit.js'`,
    `export const open = (session, changed, cellEditing) => mount(session, [${locales}], [${plugins}], changed, cellEditing${kind === 'doc' ? ', bindWordInteraction' : ''})`);
  await writeFile(resolve(root, kind + '.js'), imports.join('\n') + '\n');
}
await build({
  configFile: false, envDir: false, root, base: './', publicDir: false, define: { 'process.env': '{}' }, worker: { format: 'es' },
  build: { outDir: resolve(process.argv[2]), target: 'es2022', emptyOutDir: true, sourcemap: false, reportCompressedSize: false },
  plugins: [{ name: 'editor-prism-grammars', enforce: 'pre', transform(code, id) { if (/[\\/]prismjs[\\/]components[\\/]prism-[^\\/]+\.js(?:\?.*)?$/.test(id)) return `import Prism from 'prismjs';\n${code}\nexport default Prism;`; } }],
});
