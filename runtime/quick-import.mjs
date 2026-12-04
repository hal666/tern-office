import { mkdtemp, rm, stat, lstat } from 'node:fs/promises';
import { basename, dirname, extname, join } from 'node:path';
import { demand, scopedPath, workspaceRoot } from './host-scope.mjs';
import { engineDirectory } from './host-engine.mjs';

// A human action from the native pane. Do not alter the Office file, even if
// Exchange or the SDK fails. Publish only a finished, consistent v3 snapshot.
export async function quickImport(req, dispatch) {
  const workspace = await workspaceRoot(req.workspace);
  const source = await scopedPath(workspace, req.file);
  const ext = extname(source).toLowerCase();
  demand(dirname(source) === workspace && ['.docx','.xlsx'].includes(ext), '只支持当前目录的 .docx 或 .xlsx 文件。');
  const file = source + '.univer';
  const existing = await lstat(file).catch(err => { if (err.code !== 'ENOENT') throw err; });
  demand(!existing, '已有同名工作区，请直接打开它，或在其他 .univer 工作区中导入。', 'OUTPUT_EXISTS');
  await engineDirectory(req.dataDir);
  const before = await stat(source,{bigint:true});
  const folder = await mkdtemp(join(workspace,'.tern-import-'));
  const staged = join(folder,'draft.univer');
  const cmd = (op,extra={}) => dispatch({op,workspace,dataDir:req.dataDir,file:staged,...extra});
  try {
    await cmd('new');
    let worktreeId;
    try {
      const name = basename(source,extname(source));
      const draft = await cmd('tool',{tool:'worktree',args:{action:'create',name}});
      worktreeId = draft.result.worktreeId;
      await cmd('tool',{tool:'import',args:{source,name,worktreeId}});
    } finally { await cmd('close'); }
    const after = await stat(source,{bigint:true});
    demand(before.ino===after.ino && before.size===after.size && before.mtimeNs===after.mtimeNs, '导入时原文件已变更，请重新导入。', 'SOURCE_CHANGED');
    await cmd('copy',{output:file});
    return {ok:true,file,worktreeId};
  } finally { await rm(folder,{recursive:true,force:true,maxRetries:3}); }
}
