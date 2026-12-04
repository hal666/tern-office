// Copied into the pinned SDK workspace by editor_setup.py. Only the selected document kind is loaded.
import { existsSync } from 'node:fs';
import { readFile, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { build } from 'vite';

const root = resolve('editor-src');
const sets = JSON.parse(await readFile(resolve(root, 'features.json'), 'utf8'));
for (const kind of ['doc', 'sheet']) {
  const imports = [], locales = [], plugins = [];
  for (const [name, plugin] of Object.entries({ ...sets.shared, ...sets[kind] })) {
    const lib = resolve('node_modules', name, 'lib');
    if (existsSync(resolve(lib, 'index.css'))) imports.push(`import '${name}/lib/index.css'`);
    if (existsSync(resolve(lib, 'es/locale/zh-CN.js'))) {
      const local = 'locale' + locales.length;
      imports.push(`import ${local} from '${name}/locale/zh-CN'`);
      locales.push(local);
    }
    if (plugin) {
      imports.push(`import { ${plugin} } from '${name}'`);
      plugins.push(`['${name}', ${plugin}]`);
    }
  }
  if (kind === 'doc') {
    // Without an executor, the SDK recalculates the entire document on every text mutation.
    imports.push(`import { UniverDocsLayoutWorkerPlugin } from '@univerjs/docs'`);
    imports.push(`import WordLayoutWorker from './word-layout.worker.js?worker'`);
    imports.push(`import { bindWordInteraction } from './word-interaction.js'`);
    plugins.push(`['@univerjs/docs', UniverDocsLayoutWorkerPlugin, { workerFactory: () => new WordLayoutWorker() }]`);
  }
  const facades = kind === 'doc' ? ['docs'] : ['docs', 'sheets', 'sheets-ui'];
  imports.push(...facades.map(name => `import '@univerjs/${name}/facade'`));
  imports.push(`import { mount } from './unit.js'`);
  imports.push(`export const open = (session, changed, cellEditing) => mount(session, [${locales}], [${plugins}], changed, cellEditing${kind === 'doc' ? ', bindWordInteraction' : ''})`);
  await writeFile(resolve(root, kind + '.js'), imports.join('\n') + '\n');
}
await build({
  configFile: false, envDir: false, root, base: './', publicDir: false,
  define: { 'process.env': '{}' },
  worker: { format: 'es' }, // The SDK lazy-loads language-specific hyphenation dictionaries.
  build: { outDir: resolve(process.argv[2]), target: 'es2022', emptyOutDir: true, sourcemap: false, reportCompressedSize: false },
  plugins: [{
    // Published Prism grammar scripts use a global; wire each to the same local Prism module.
    name: 'editor-prism-grammars', enforce: 'pre', transform(code, id) {
      if (/[\\/]prismjs[\\/]components[\\/]prism-[^\\/]+\.js(?:\?.*)?$/.test(id)) {
        return `import Prism from 'prismjs';\n${code}\nexport default Prism;`;
      }
    },
  }],
});
