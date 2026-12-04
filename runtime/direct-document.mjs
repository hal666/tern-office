import { createHash, randomUUID } from 'node:crypto';
import { execFile } from 'node:child_process';
import { lstat, mkdir, mkdtemp, open, readFile, realpath, rm, stat, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { promisify } from 'node:util';
import { demand, failure, object } from './host-scope.mjs';
import { prepareOffice } from './direct-package.mjs';
import { fileLimit, unpack } from './direct-zip.mjs';

const run=promisify(execFile), helper=fileURLToPath(new URL('../bin/windows/office-preview.exe',import.meta.url));
const hash=b=>createHash('sha256').update(b).digest('hex');
const stamp=s=>[s.dev,s.ino,s.size,s.mtimeNs,s.ctimeNs].join(':');
const changed=()=>failure('SOURCE_CHANGED','原文件或此编辑会话已更改，不会覆盖；请下载编辑副本或重新打开原文件。');
export async function editorInstallation(dataDir,file) {
  const configured=process.env.TERN_OFFICE_ENGINE_DIR || path.join(dataDir,'engine');
  demand(path.isAbsolute(configured),'编辑器安装路径无效。','ENGINE_MISMATCH');
  const root=await realpath(configured).catch(e=>{if(e.code==='ENOENT')throw failure('ENGINE_NOT_INSTALLED','尚未安装完整 Univer 编辑器，请先安装。');throw e;});
  const assets=path.join(root,'artifacts','editor'), module=path.join(root,'lib','direct-exchange.mjs');
  const [page,exchange]=await Promise.all([path.join(assets,'index.html'),module].map(p=>stat(p).catch(e=>{if(e.code!=='ENOENT')throw e;})));
  demand(page?.isFile() && exchange?.isFile(),'完整 Univer 编辑器尚未安装，请安装或修复编辑器。','EDITOR_NOT_INSTALLED');
  // Older private bundles still work for spreadsheets; only Word needs the new input path.
  if (/\.docx?$/i.test(file)) {
    let format;
    try { format=JSON.parse(await readFile(path.join(root,'editor.json'),'utf8'))?.format; }
    catch(e){if(e.code!=='ENOENT' && !(e instanceof SyntaxError))throw e;}
    demand(format===2,'Word 编辑组件需要更新。更新不会关闭已打开的文档。','EDITOR_UPDATE_REQUIRED');
  }
  demand(Boolean(process.env.UNIVER_LICENSE)===Boolean(process.env.UNIVER_LICENSE_KEY),'请同时配置 Univer 许可证及密钥，或同时移除以使用评估模式。','LICENSE_CONFIGURATION');
  return {root,assets,module};
}
async function native(args) {
  let stdout;
  try {({stdout}=await run(helper,args,{windowsHide:true,timeout:120000,maxBuffer:64*1024,encoding:'utf8'}));}
  catch(e){if(!e.stdout)throw failure('NATIVE_FAILED','本地 Office 安全转换或保存失败，请检查文件及原生组件。');stdout=e.stdout;}
  let reply;try{reply=JSON.parse(stdout);}catch{throw failure('NATIVE_FAILED','本地 Office 组件返回了无效结果。');}
  if(reply.ok!==true){if(reply.code==='SOURCE_CHANGED')throw changed();throw failure('NATIVE_FAILED',typeof reply.error==='string'?reply.error:'本地 Office 组件未完成操作。');}
}
async function staged(dataDir,fn) {
  const root=path.join(dataDir,'host-private');await mkdir(root,{recursive:true,mode:0o700});
  const dir=await mkdtemp(path.join(root,'direct-'));
  try{return await fn(dir);}finally{await rm(dir,{force:true,recursive:true,maxRetries:3});}
}
async function fileState(file) {
  const meta=await lstat(file,{bigint:true});
  if(!meta.isFile() || await realpath(file)!==file)throw changed();
  demand(meta.size>0n && meta.size<=BigInt(fileLimit),'完整编辑器支持不超过 50 MiB 的非空 Office 文件。','FILE_TOO_LARGE');
  return meta;
}
async function readSource(file) {
  const before=await fileState(file),handle=await open(file,'r');
  try {
    if(stamp(before)!==stamp(await handle.stat({bigint:true})))throw changed();
    // Allocate at the checked size, never read an unbounded growing source.
    const bytes=Buffer.allocUnsafe(Number(before.size));let n=0;
    while(n<bytes.length){const {bytesRead}=await handle.read(bytes,n,bytes.length-n,n);if(!bytesRead)throw changed();n+=bytesRead;}
    if(stamp(before)!==stamp(await fileState(file)))throw changed();
    return {bytes,meta:before};
  }finally{await handle.close();}
}
export async function documentSession({file,dataDir},engine) {
  let sdk;try{sdk=await import(pathToFileURL(engine.module).href);}catch{throw failure('ENGINE_INCOMPLETE','无法加载本机 Office 转换组件，请修复完整编辑器。');}
  demand(typeof sdk.importBuffer==='function' && typeof sdk.exportToBuffer==='function' && typeof sdk.SaxesParser==='function','Office 转换组件版本不兼容，请修复完整编辑器。','ENGINE_MISMATCH');
  if(process.env.UNIVER_LICENSE)await sdk.configureExchange({license:process.env.UNIVER_LICENSE,licenseKey:process.env.UNIVER_LICENSE_KEY});
  const ext=path.extname(file).toLowerCase(),kind=ext.startsWith('.doc')?'doc':'sheet',format=kind==='doc'?'docx':'xlsx',legacy=ext!=='.'+format,name=path.basename(file),unitId=randomUUID();
  const options=kind==='sheet'?{type:2,formulaCalculation:sdk.FormulaCalculationMode.NO}:{type:1};
  let current;
  async function refresh() {
    if(current && stamp(await fileState(file))===current.stamp)return current;
    const {bytes,meta}=await readSource(file),sourceHash=hash(bytes);
    const input=legacy ? await staged(dataDir,async dir=>{const source=path.join(dir,'input'+ext),out=path.join(dir,'converted.'+format);await writeFile(source,bytes,{flag:'wx',mode:0o600});await native(['modernize',source,out]);return (await readSource(await realpath(out))).bytes;}) : bytes;
    const safe=prepareOffice(input,kind,sdk.SaxesParser);
    let snapshot;try{snapshot=await sdk.importBuffer(safe.bytes,{...options,unitId,fileName:path.basename(name,ext)+'.'+format});}catch{throw failure('IMPORT_FAILED','无法将此 Office 文件安全导入完整编辑器，请使用原生预览。');}
    demand(snapshot?.id===unitId,'转换组件未能建立独立文档。','IMPORT_FAILED');
    const reason=legacy ? `旧版格式仅转换可读取的文字或单元格；样式、对象和公式可能不保留。可下载 .${format} 编辑副本，原文件不会被覆盖。` : meta.nlink!==1n || (meta.mode & 0o200n)===0n ? '原文件为只读或硬链接，只能下载编辑副本。' : safe.reason ? safe.reason+' 可下载编辑副本；未转换的内容不会写回原文件。' : '';
    current={stamp:stamp(meta),hash:sourceHash,revision:randomUUID(),snapshot,canSave:!reason,reason}; return current;
  }
  // Operations are serialized by the HTTP session. A superseded tab may still export
  // its own edits even after a successful save in another tab or external replacement.
  async function render(snapshot) {
    demand(object(snapshot) && snapshot.id===unitId && (kind==='doc'?object(snapshot.body) && typeof snapshot.body.dataStream==='string':object(snapshot.sheets) && Array.isArray(snapshot.sheetOrder)),'无效的文档快照。','INVALID_SNAPSHOT');
    try {
      const result=await sdk.exportToBuffer(snapshot,{...options,format,files:{load:()=>{throw failure('UNSAFE_RESOURCE','无法导出文档外部的资源。');}}});
      demand(result?.length>=22 && result.length<=fileLimit,'转换结果超过安全上限。','EXPORT_FAILED');
      return Buffer.isBuffer(result)?result:Buffer.from(result.buffer,result.byteOffset,result.byteLength);
    }catch(e){if(e.code==='UNSAFE_RESOURCE')throw e;throw failure('EXPORT_FAILED',e.code==='QUOTA_EXCEEDED'?'Univer 导出额度已用尽，请检查许可证。':'未能生成 Office 文件，请检查许可证、文档内容及资源；原文件未变更。');}
  }
  return {
    name,format,
    async snapshot(){
      const {revision,snapshot,canSave,reason}=await refresh();
      return {kind,name,revision,snapshot,canSave,reason,...(process.env.UNIVER_LICENSE ? {browserLicense:process.env.UNIVER_LICENSE} : {notice:'当前为 Univer 评估模式，导出副本可能带有水印；带水印的结果不会覆盖原文件。'})};
    },
    async save({revision,snapshot}) {
      if(!current || revision!==current.revision)throw changed();
      const source=await fileState(file).catch(e=>{
        if(['ENOENT','ENOTDIR','EACCES','EPERM','FILE_TOO_LARGE'].includes(e.code))throw changed();
        throw e;
      });
      if(stamp(source)!==current.stamp)throw changed();
      demand(current.canSave && !legacy,'此文件仅支持下载编辑副本。','COPY_ONLY');
      const bytes=await render(snapshot);
      // Exchange evaluation may legitimately add visible, linked watermark drawings.
      // Never remove or modify them, and never introduce them into the user's original.
      if([...unpack(bytes).keys()].some(k=>/\/univerWatermark[^/]*\.xml$/i.test(k))){
        current.canSave=false;
        current.reason='Univer 在此结果中加入了许可证水印，不能覆盖原文件；可下载带水印的编辑副本。';
        throw failure('COPY_ONLY',current.reason);
      }
      const digest=hash(bytes);
      await staged(dataDir,async dir=>{const generated=path.join(dir,'edited.'+format);await writeFile(generated,bytes,{flag:'wx',mode:0o600});await native(['replace-office',file,generated,current.hash]);});
      const saved=await readSource(file);
      if(hash(saved.bytes)!==digest)throw changed();
      current={revision:randomUUID(),snapshot,stamp:stamp(saved.meta),hash:digest,canSave:true,reason:''};
      return {ok:true,revision:current.revision};
    },
    async export({snapshot}){return render(snapshot);},
  };
}
