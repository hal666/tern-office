// Adapted from DreamNum's dsh-univer-office v0.6.2 tool contracts (Apache-2.0).
// Tern uses MCP/JSON Schema. A model may submit a draft, never merge/discard it.
const str = { type: 'string', minLength: 1 }, num = { type: 'number' }, pos = { type: 'integer', minimum: 1 }
const oneOf = (...values) => ({ type: 'string', enum: values })
const list = (items) => ({ type: 'array', minItems: 1, items })
const obj = (properties, required = []) => ({ type: 'object', additionalProperties: false, properties, required })
const strings = list(str), pages = list({ anyOf: [pos, str] }), kinds = oneOf('doc', 'sheet', 'slide', 'base', 'board')
const file = { ...str, description: 'Path to a .univer file in the configured workspace.' }
const scope = { file, worktreeId: str, unitId: str }
const visual = { ...scope, output: str }
const tool = (id, description, properties, required) => ({ name: 'univer_' + id, description, inputSchema: obj(properties, required) })
export const catalog = [
  tool('new', 'Create an empty v3 .univer file, never overwrite.', { file }, ['file']),
  tool('status', 'Read units and worktrees before choosing a target.', scope, ['file']),
  tool('worktree', 'Create a draft, mark it ready for human review, or reopen it. Final review happens in Tern.', { file, action: oneOf('create', 'ready', 'reopen'), worktreeId: str, name: str }, ['file','action']),
  tool('unit', 'Create or remove a unit in a draft. Create needs kind and name; remove needs unitId.', { ...scope, action: oneOf('create','remove'), kind: kinds, name: str }, ['action','file','worktreeId']),
  tool('import', 'Import a local .docx, .xlsx, .pptx, .csv or .tsv into a named unit in a draft without changing the source.', { file, source: str, worktreeId: str, name: str, docType: oneOf('traditional','modern') }, ['file','source','worktreeId','name']),
  tool('inspect', 'Read a specific unit on trunk or in one worktree; narrow the sheet range or board element IDs when possible.', { ...scope, range: str, elementIds: strings }, ['file','unitId']),
  tool('execute', 'Run operator-authorized local JavaScript through the version-matched Facade against a draft unit. Supply exactly one of code or codeFile. This is trusted code, not sandboxed.', { ...scope, code: str, codeFile: str }, ['file','unitId','worktreeId']),
  tool('export', 'Export a unit to a new Office or delimited file. Use worksheetId or tableId to select a table for CSV/TSV.', { ...visual, worksheetId: str, tableId: str }, ['file','unitId','output']),
  tool('lint', 'Check selected Slide pages for layout problems.', { ...scope, pages }, ['file','unitId']),
  tool('compile_svg', 'Compile a workspace SVG onto a 1-based page in a draft Slide.', { ...scope, source: str, page: pos, mode: oneOf('replace','add') }, ['file','source','unitId','worktreeId','page']),
  tool('screenshot', 'Capture a unit or target to PNG files in an output directory; returns images. Select exactly one of sheet, paged or board selectors.', { ...visual, range: str, sheetName: str, pages, contactSheet: {type:'boolean'}, tileColumns: pos, tileRows: pos, region: obj({left:num,top:num,width:num,height:num},['left','top','width','height']), elementIds: strings, padding: num, scale: { type: 'number', minimum: 0.1, maximum: 4 } }, ['file','unitId','output']),
  tool('print_pdf', 'Print a supported unit into a new PDF file.', visual, ['file','unitId','output']),
  tool('api', 'Look up Facade API names (find) or a class/member signature (show) in the bundled SDK reference.', {action:oneOf('find','show'),queries:strings,unit:kinds,limit:pos}, ['action','queries']),
  tool('resources', 'Find licensed resources or export them inside the workspace. Read uses handle; export uses handles and output.', {action:oneOf('registries','find','read','export','clear-cache'),queries:strings,registries:strings,limit:pos,handle:str,handles:strings,output:str}, ['action'])
]

// Validate the small JSON Schema vocabulary actually published above, before invoking a provider.
function valid(s,v) {
  if (s.anyOf) return s.anyOf.some(x => valid(x,v))
  if (s.type === 'array') return Array.isArray(v) && v.length >= s.minItems && v.every(x => valid(s.items,x))
  if (s.type === 'object') return v !== null && typeof v === 'object' && !Array.isArray(v) && s.required.every(k => Object.hasOwn(v,k)) && Object.keys(v).every(k => Object.hasOwn(s.properties,k) && valid(s.properties[k],v[k]))
  if (s.type === 'integer' ? !Number.isSafeInteger(v) : typeof v !== s.type) return false
  return (!s.enum || s.enum.includes(v)) && (!s.minLength || v.trim().length >= s.minLength) && (s.minimum === undefined || v >= s.minimum) && (s.maximum === undefined || v <= s.maximum)
}
export function requestFor(t, input, workspace, dataDir) {
  if (!valid(t.inputSchema,input)) throw new Error('Invalid arguments for ' + t.name + '; see tools/list.')
  const {file: path, ...args} = input
  if (t.name === 'univer_execute' && Boolean(args.code) === Boolean(args.codeFile)) throw new Error('Provide exactly one of code or codeFile.')
  if (t.name === 'univer_screenshot') {
    const {worktreeId,unitId,output,range,sheetName,pages,contactSheet,tileColumns,tileRows,region,elementIds,padding,scale} = args
    const sheet = range !== undefined || sheetName !== undefined, paged = pages !== undefined || contactSheet === true || tileColumns !== undefined || tileRows !== undefined, board = region !== undefined || elementIds !== undefined || padding !== undefined
    if (Number(sheet)+Number(paged)+Number(board)>1 || (sheet&&!range) || ((tileColumns !== undefined || tileRows !== undefined) && (!contactSheet || !tileColumns || !tileRows)) || (padding !== undefined && !region && !elementIds)) throw new Error('Incompatible screenshot selectors.')
    const target = sheet ? {kind:'sheet-range',range,sheetName,scale} : paged ? {kind:'paged-unit',pages,scale,contactSheet:contactSheet ? (tileColumns ? {tile:{columns:tileColumns,rows:tileRows}} : {}) : undefined} : board ? {kind:'board-content',region,elementIds,padding,scale} : scale ? {kind:'unit-viewport',scale} : undefined
    return {op:'tool',tool:t.name,file:path,workspace,dataDir,args:{worktreeId,unitId,output,target}}
  }
  return {op:'tool', tool:t.name, file:path, workspace,dataDir,args}
}
