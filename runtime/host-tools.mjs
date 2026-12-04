import { copyFile, lstat, mkdir, mkdtemp, rm, rmdir } from 'node:fs/promises';
import { constants } from 'node:fs';
import path from 'node:path';
import { demand, failure, object, safeId, scopedPath } from './host-scope.mjs';

const units = ['sheet', 'doc', 'slide', 'base', 'board'];
const methods = new Map(Object.entries({
  status: 'status', worktree: 'worktree', unit: 'unit', inspect: 'inspectUnitContent', execute: 'executeUnitContent',
  import: 'importUnitContent', export: 'exportUnitContent', lint: 'lintUnitLayout', screenshot: 'screenshotUnit',
  'print-pdf': 'printUnitPdf', 'compile-svg': 'compileSvg', api: 'apiReference', resources: 'resources',
}));
export function toolName(value) {
  demand(typeof value === 'string', 'tool name is required.');
  const name = value.replace(/^univer_/, '').replaceAll('_', '-');
  demand(name === 'new' || methods.has(name), 'Unknown Univer tool.');
  return name;
}
function keys(args, names) {
  demand(object(args) && Object.keys(args).every(k => names.includes(k)), 'Unsupported tool argument(s).');
}
const string = x => typeof x === 'string' && x.trim().length > 0;
const positive = x => Number.isSafeInteger(x) && x > 0;
const list = (x, item) => Array.isArray(x) && x.length > 0 && x.every(item);
const pages = x => list(x, v => positive(v) || string(v));
const strings = x => list(x, string);
function validateTarget(target) {
  demand(object(target), 'Expected a screenshot target.');
  const {kind, scale} = target;
  const shape = {'sheet-range':['range','sheetName'], 'paged-unit':['pages','contactSheet'], 'board-content':['elementIds','region','padding'], 'unit-viewport':[]};
  demand(Object.hasOwn(shape, kind), 'Unsupported screenshot target.');
  keys(target, ['kind','scale',...shape[kind]]);
  demand(scale === undefined ? kind !== 'unit-viewport' : Number.isFinite(scale) && scale >= 0.1 && scale <= 4, 'scale must be 0.1–4.');
  if (kind === 'sheet-range') demand(string(target.range) && (target.sheetName === undefined || string(target.sheetName)), 'Expected a Sheet range.');
  if (target.pages !== undefined) demand(pages(target.pages), 'Invalid page selection.');
  if (target.contactSheet !== undefined) {
    keys(target.contactSheet, ['tile']);
    if (target.contactSheet.tile !== undefined) {
      const t = target.contactSheet.tile;
      keys(t, ['columns','rows']); demand(positive(t.columns) && positive(t.rows), 'Invalid tile dimensions.');
    }
  }
  if (target.region !== undefined) {
    const r = target.region; keys(r, ['left','top','width','height']);
    demand([r.left,r.top,r.width,r.height].every(Number.isFinite) && r.width > 0 && r.height > 0, 'Invalid Board region.');
  }
  if (target.padding !== undefined) demand(Number.isFinite(target.padding) && target.padding >= 0 && (target.elementIds || target.region), 'Invalid Board padding.');
  if (target.elementIds !== undefined) demand(strings(target.elementIds), 'Invalid Board element IDs.');
}
// Select the discriminated union before passing anything to the Provider. In particular there is no
// argument that selects a provider, workspace policy, gateway, credentials or a review override.
export async function toolArguments(name, args, workspace) {
  demand(object(args), 'args must be an object.');
  let required = [], optional = [];
  const action = args.action;
  switch (name) {
    case 'new': break;
    case 'status': optional = ['unitId','worktreeId']; break;
    case 'worktree':
      demand(action !== 'merge' && action !== 'discard', 'Review and confirm this action in the Viewer.', 'HUMAN_REVIEW_REQUIRED');
      demand(['create','ready','reopen'].includes(action), 'Unsupported worktree action.');
      required = action === 'create' ? ['action'] : ['action','worktreeId'];
      if (action === 'create') optional = ['name']; break;
    case 'unit':
      demand(['create','remove'].includes(action), 'Unsupported Unit action.');
      required = ['action','worktreeId',...(action === 'create' ? ['kind','name'] : ['unitId'])]; break;
    case 'inspect': required = ['unitId']; optional = ['worktreeId','range','elementIds']; break;
    case 'execute':
      demand((args.code !== undefined) !== (args.codeFile !== undefined), 'Supply exactly one of code and codeFile.');
      required = ['unitId','worktreeId',args.code === undefined ? 'codeFile' : 'code']; break;
    case 'import': required = ['source','name','worktreeId']; optional = ['docType']; break;
    case 'export': required = ['output','unitId']; optional = ['worktreeId','worksheetId','tableId']; break;
    case 'lint': required = ['unitId']; optional = ['worktreeId','pages']; break;
    case 'screenshot': required = ['unitId','output']; optional = ['worktreeId','target']; break;
    case 'print-pdf': required = ['unitId','output']; optional = ['worktreeId']; break;
    case 'compile-svg': required = ['unitId','worktreeId','source','page']; optional = ['mode']; break;
    case 'api':
      demand(['find','show'].includes(action), 'Unsupported API action.');
      required = ['action','queries']; if (action === 'find') optional = ['unit','limit']; break;
    case 'resources':
      demand(['registries','find','read','export','clear-cache'].includes(action), 'Unsupported resource action.');
      required = ['action', ...({find:['queries'],read:['handle'],export:['handles','output']}[action] ?? [])];
      if (action === 'find') optional = ['registries','limit']; break;
    default: throw failure('INVALID_REQUEST', 'Unknown tool.');
  }
  keys(args, [...required,...optional]);
  for (const k of required) demand(Object.hasOwn(args,k), `${k} is required.`);
  const clean = {...args};
  for (const [k,v] of Object.entries(args)) {
    if (['unitId','worktreeId'].includes(k)) demand(safeId(v), `Invalid ${k}.`);
    else if (k === 'kind' || k === 'unit') demand(units.includes(v), 'Unsupported Unit kind.');
    else if (k === 'docType') demand(['traditional','modern'].includes(v), 'Unsupported docType.');
    else if (k === 'mode') demand(['replace','add'].includes(v), 'Unsupported SVG mode.');
    else if (k === 'target') validateTarget(v);
    else if (k === 'pages') demand(pages(v), 'Invalid pages.');
    else if (k === 'page' || k === 'limit') demand(positive(v), `Invalid ${k}.`);
    else if (['queries','registries','handles','elementIds'].includes(k)) demand(strings(v), `Invalid ${k}.`);
    else demand(string(v), `Expected non-empty ${k}.`);
    if (k === 'source' || k === 'codeFile') clean[k] = await scopedPath(workspace, v);
    if (k === 'output') clean.output = await scopedPath(workspace, v, { output:true, directory:directoryOutput(name) });
  }
  return clean;
}
const directoryOutput = name => name === 'resources' || name === 'screenshot';
export async function invokeTool(service, name, request, signal) {
  const target = request.output;
  const invoke = args => service[methods.get(name)](args, signal);
  if (!target) return invoke(request);
  // Provider writes ordinary output paths. Do not let a successful export overwrite an existing
  // user document; publish single files with COPYFILE_EXCL only after rendering succeeds.
  const exists = await lstat(target).catch(e => { if (e.code !== 'ENOENT') throw e; });
  demand(!exists, 'Output already exists. Choose a new name.', 'OUTPUT_EXISTS');
  await mkdir(path.dirname(target), {recursive:true});
  if (directoryOutput(name)) {
    await mkdir(target); // exclusively reserve the directory; no pre-existing child links
    try { return await invoke({...request, outputWorkspace:request.workspace}); }
    catch (error) { await rmdir(target).catch(() => {}); throw error; }
  }
  const temp = await mkdtemp(path.join(path.dirname(target), '.tern-export-'));
  try {
    const staged = path.join(temp, path.basename(target));
    const result = await invoke({...request, output:staged, outputWorkspace:request.workspace});
    if (!result.ok) return result;
    await scopedPath(request.workspace, target, {output:true});
    await copyFile(staged, target, constants.COPYFILE_EXCL);
    for (const key of Object.keys(result.result)) if (result.result[key] === staged) result.result[key] = target;
    return result;
  } finally { await rm(temp, {recursive:true,force:true}); }
}
