import test from 'node:test';
import assert from 'node:assert/strict';
import http from 'node:http';
import { mkdtemp, mkdir, readFile, readdir, realpath, rename, rm, symlink, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { documentSession, editorInstallation } from '../runtime/direct-document.mjs';
import { editorServer } from '../runtime/direct-http.mjs';
import { prepareOffice } from '../runtime/direct-package.mjs';
import { contents, member, pack, unpack } from '../runtime/direct-zip.mjs';

const engine=process.env.TERN_OFFICE_TEST_ENGINE;
const relns='http://schemas.openxmlformats.org/package/2006/relationships',ops='http://schemas.openxmlformats.org/officeDocument/2006/relationships',ctns='http://schemas.openxmlformats.org/package/2006/content-types',wordns='http://schemas.openxmlformats.org/wordprocessingml/2006/main',ssns='http://schemas.openxmlformats.org/spreadsheetml/2006/main';
const relation=(id,type,target,more='')=>`<Relationship Id="${id}" Type="${ops}/${type}" Target="${target}" ${more}/>`;
const rels=(...items)=>`<Relationships xmlns="${relns}">${items.join('')}</Relationships>`;
function example(kind,rich=false){
  const m=kind==='doc'?'word/document.xml':'xl/workbook.xml',files={
    '[Content_Types].xml':`<Types xmlns="${ctns}"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/${m}" ContentType="application/vnd.openxmlformats-officedocument.${kind==='doc'?'wordprocessingml.document':'spreadsheetml.sheet'}.main+xml"/>${kind==='sheet'?'<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>':''}</Types>`,
    '_rels/.rels':rels(relation('rId1','officeDocument',m)),
    [m]:kind==='doc'?`<w:document xmlns:w="${wordns}"><w:body><w:p><w:r><w:t>Before</w:t></w:r>${rich?'<w:object><w:t>Embedded payload</w:t></w:object>':''}</w:p></w:body></w:document>`:`<workbook xmlns="${ssns}" xmlns:r="${ops}"><sheets><sheet name="Sheet1" sheetId="1" r:id="s1"/></sheets></workbook>`,
  };
  if(kind==='sheet'){files['xl/_rels/workbook.xml.rels']=rels(relation('s1','worksheet','worksheets/sheet1.xml'));files['xl/worksheets/sheet1.xml']=`<worksheet xmlns="${ssns}"><sheetData><row r="1"><c r="A1" t="n"><v>42</v></c></row></sheetData></worksheet>`;}
  if(rich){files['word/embeddings/oleObject1.bin']='Private OLE payload';files['word/_rels/document.xml.rels']=rels(relation('rIdObj','oleObject','embeddings/oleObject1.bin'),relation('rIdRemote','attachedTemplate','https://invalid.example/never','TargetMode="External"'));}
  return pack(Object.entries(files).map(([n,v])=>member(n,v)));
}
async function scoped(t,kind,bytes,ext=kind==='doc'?'docx':'xlsx'){const base=await mkdtemp(path.join(tmpdir(),'tern-direct-test-'));t.after(()=>rm(base,{recursive:true,force:true,maxRetries:3}));const dir=path.join(base,'files'),dataDir=path.join(base,'private');await mkdir(dir);const file=path.join(dir,'原件.'+ext);await writeFile(file,bytes);const module=path.join(engine,'lib','direct-exchange.mjs'),doc=await documentSession({file:await realpath(file),dataDir},{module});return {base,dir,file,dataDir,doc,sdk:await import(pathToFileURL(module).href)};}
function request(origin,p,method='GET',headers={},data){const u=new URL(origin);return new Promise((resolve,reject)=>{const req=http.request({hostname:'127.0.0.1',port:u.port,path:p,method,headers:{host:u.host,...headers}},res=>{const parts=[];res.on('data',p=>parts.push(p));res.on('end',()=>resolve({status:res.statusCode,headers:res.headers,body:Buffer.concat(parts)}));});req.on('error',reject);req.end(data);});}

test('mixed Windows separators apply only to empty folder markers, never to Office part names',()=>{
  const files=[member('word/document.xml','text')];
  const folders=['word\\theme/','word\\_rels/','xl\\worksheets\\'].map(name=>member(name,''));
  assert.deepEqual([...unpack(pack([...files,...folders])).keys()],['word/document.xml']);
  for(const extra of [member('word\\document.xml','text'),member('word\\theme/','not a directory'),member('word\\..\\theme/','')]){
    assert.throws(()=>unpack(pack([...files,extra])),{code:'INVALID_OFFICE'});
  }
});

test('both document kinds import through Exchange with mixed-separator directory markers',{skip:!engine},async t=>{
  for(const kind of ['doc','sheet']){
    const dir=kind==='doc'?'word':'xl',source=pack([...unpack(example(kind)).values(),...['theme','_rels'].map(s=>member(dir+'\\'+s+'/',''))]);
    const {doc,file}=await scoped(t,kind,source),{snapshot}=await doc.snapshot();
    if(kind==='doc')assert.match(snapshot.body.dataStream,/Before/);
    else assert.equal(Number(snapshot.sheets[snapshot.sheetOrder[0]].cellData[0][0].v),42);
    assert.deepEqual(await readFile(file),source);
  }
});

test('real Exchange opens an embedded-object Word file as inert editable text; download keeps edits, never original bytes',{skip:!engine},async t=>{
  const source=example('doc',true),{file,dir,doc,sdk}=await scoped(t,'doc',source),safe=prepareOffice(source,'doc',sdk.SaxesParser),zip=unpack(safe.bytes);
  assert.ok(!zip.has('word/embeddings/oleObject1.bin'));assert.doesNotMatch(contents(zip.get('word/_rels/document.xml.rels')).toString(),/template|https:|oleObject/i);
  const server=await editorServer(doc,path.dirname(file));t.after(()=>server.close());const link=new URL(server.launch());
  assert.equal((await request(link.origin,'/api/snapshot')).status,403);
  assert.equal((await request(link.origin,link.pathname,'GET',{origin:'https://foreign.invalid'})).status,403);
  const first=await request(link.origin,link.pathname);assert.equal(first.status,303);assert.equal(first.headers.location,'/');const cookie=first.headers['set-cookie'][0].split(';')[0];
  assert.notEqual((await request(link.origin,link.pathname)).status,303);const again=new URL(server.launch());assert.equal(again.origin,link.origin);assert.notEqual(again.pathname,link.pathname);
  const read=await request(link.origin,'/api/snapshot','GET',{cookie});assert.equal(read.status,200);const {snapshot,revision,canSave}=JSON.parse(read.body);assert.equal(canSave,false);assert.match(snapshot.body.dataStream,/Before/);assert.doesNotMatch(JSON.stringify(snapshot),/Embedded payload|invalid.example|Private OLE/);
  snapshot.body.dataStream=snapshot.body.dataStream.replace('Before','Edited');const data=JSON.stringify({revision,snapshot}),hdr={cookie,origin:link.origin,'content-type':'application/json'};
  assert.equal((await request(link.origin,'/api/save','POST',{...hdr,origin:'http://localhost'},data)).status,403);assert.equal((await request(link.origin,'/api/save','POST',{cookie,'content-type':'application/json'},data)).status,403);
  assert.equal((await request(link.origin,'/api/export?file=c:/other.docx','POST',hdr,data)).status,404);
  assert.equal((await request(link.origin,'/api/save','POST',hdr,data)).status,409);
  const exported=await request(link.origin,'/api/export','POST',hdr,data);assert.equal(exported.status,200,exported.body.toString().slice(0,120));assert.match(exported.headers['content-disposition'],/^attachment;/);
  const result=await sdk.importBuffer(exported.body,{type:1,fileName:'edited.docx'});assert.match(result.body.dataStream,/Edited/);assert.deepEqual(await readFile(file),source);assert.deepEqual(await readdir(dir),[path.basename(file)]);
});

test('rich source retains its local raster image through an actual offline workbook exchange',{skip:!engine},async t=>{
  const source=await readFile(new URL('./fixtures/sample.xlsx',import.meta.url)),{doc,sdk}=await scoped(t,'sheet',source);const state=await doc.snapshot();assert.equal(state.canSave,false);assert.match(JSON.stringify(state.snapshot),/data:image\/png;base64,/);
  const id=state.snapshot.sheetOrder[0];state.snapshot.sheets[id].cellData[0][0]={t:1,v:'图像保留'};
  const out=await doc.export(state),reopened=await sdk.importBuffer(out,{type:2,fileName:'copy.xlsx'});
  assert.equal(reopened.sheets[reopened.sheetOrder[0]].cellData[0][0].v,'图像保留');
  // The evaluation renderer may add a licensed drawing to the image's sheet. Follow
  // the actual exported OPC graph rather than assuming a particular drawing filename.
  const zip=unpack(out);
  const part=n=>contents(zip.get(n)).toString();
  const related=(parent,id)=>{
    const rel=path.posix.join(path.posix.dirname(parent),'_rels',path.posix.basename(parent)+'.rels');
    const parser=new sdk.SaxesParser();let dest;
    parser.on('opentag',tag=>{if(tag.attributes.Id===id)dest=tag.attributes.Target;});parser.write(part(rel)).close();
    assert.ok(dest);return dest.startsWith('/')?dest.slice(1):path.posix.join(path.posix.dirname(parent),dest);
  };
  const sheet='xl/worksheets/sheet2.xml',drawing=related(sheet,part(sheet).match(/<drawing\b[^>]*r:id="([^"]+)"/)[1]);
  const image=related(drawing,part(drawing).match(/\br:embed="([^"]+)"/)[1]);
  assert.deepEqual(contents(zip.get(image)),contents(unpack(source).get('xl/media/image1.png')));
});

test('checked source save rotates revision; stale tabs can still download and external replacements survive',{skip:!engine},async t=>{
  for(const kind of ['doc','sheet']){
    const source=example(kind),{doc,file,dir,sdk}=await scoped(t,kind,source),s=await doc.snapshot();assert.equal(s.canSave,true,s.reason);
    if(kind==='doc')s.snapshot.body.dataStream=s.snapshot.body.dataStream.replace('Before','Edited');else s.snapshot.sheets[s.snapshot.sheetOrder[0]].cellData[0][0].v=73;
    let revision=s.revision,bytes;
    try{
      const saved=await doc.save(s);revision=saved.revision;assert.notEqual(revision,s.revision);bytes=await readFile(file);assert.notDeepEqual(bytes,source);
      await assert.rejects(doc.save(s),{code:'SOURCE_CHANGED'});
    }catch(e){
      assert.equal(e.code,'COPY_ONLY');assert.match(e.message,/水印/);assert.deepEqual(await readFile(file),source);
      bytes=await doc.export(s);assert.ok([...unpack(bytes).keys()].some(n=>/univerWatermark/i.test(n)));
    }
    const result=await sdk.importBuffer(bytes,{type:kind==='doc'?1:2,fileName:path.basename(file)});
    if(kind==='doc')assert.match(result.body.dataStream,/Edited/);
    else {const cell=result.sheets[result.sheetOrder[0]].cellData[0][0];assert.equal(cell.t,2);assert.equal(Number(cell.v),73);}
    const replacement=Buffer.from('Other application replaced this file');await writeFile(file,replacement);
    await assert.rejects(doc.save({...s,revision}),{code:'SOURCE_CHANGED'});assert.ok((await doc.export(s)).length);assert.deepEqual(await readFile(file),replacement);assert.deepEqual(await readdir(dir),[path.basename(file)]);
  }
});

test('BIFF source opens through local native conversion and only downloads as an edited XLSX',{skip:!engine},async t=>{
  const source=await readFile(new URL('./fixtures/sample.xls',import.meta.url)),{doc,file,dir,sdk}=await scoped(t,'sheet',source,'xls'),s=await doc.snapshot();
  assert.equal(s.canSave,false);assert.match(s.reason,/公式/);const first=s.snapshot.sheets[s.snapshot.sheetOrder[0]];assert.ok(Object.keys(first.cellData).length);
  (first.cellData[0]??={})[0]={v:'旧版编辑副本',t:1};await assert.rejects(doc.save(s),{code:'COPY_ONLY'});
  const result=await sdk.importBuffer(await doc.export(s),{type:2,fileName:'copy.xlsx'});assert.equal(result.sheets[result.sheetOrder[0]].cellData[0][0].v,'旧版编辑副本');
  assert.deepEqual(await readFile(file),source);assert.deepEqual(await readdir(dir),[path.basename(file)]);
});

test('older private builds prompt only Word to update; Excel stays available',{skip:!engine},async t=>{
  const data=await mkdtemp(path.join(tmpdir(),'tern-editor-upgrade-')),root=path.join(data,'engine');
  t.after(()=>rm(data,{recursive:true,force:true,maxRetries:3}));await mkdir(root);
  for(const name of ['artifacts','lib'])await symlink(path.join(engine,name),path.join(root,name),'junction');
  const previous=process.env.TERN_OFFICE_ENGINE_DIR;process.env.TERN_OFFICE_ENGINE_DIR=root;
  try{
    const record=path.join(root,'editor.json');
    await writeFile(record,JSON.stringify({format:1}));
    for(const file of ['旧版.DOC','报告.docx'])await assert.rejects(editorInstallation(data,file),{code:'EDITOR_UPDATE_REQUIRED'});
    const old=await editorInstallation(data,'预算.xlsx');
    const sdk=await import(pathToFileURL(old.module).href),sheet=await sdk.importBuffer(example('sheet'),{type:2,fileName:'预算.xlsx'});
    assert.equal(Number(sheet.sheets[sheet.sheetOrder[0]].cellData[0][0].v),42);
    await writeFile(record,JSON.stringify({format:2}));
    const updated=await editorInstallation(data,'报告.docx');
    assert.equal(await realpath(updated.assets),await realpath(old.assets));
  }finally{if(previous===undefined)delete process.env.TERN_OFFICE_ENGINE_DIR;else process.env.TERN_OFFICE_ENGINE_DIR=previous;}
});

test('repeated native launches share a document owner without reusing a browser ticket',{skip:!engine},async t=>{
  const {openDocument}=await import('../runtime/direct.mjs'),{address,rpc}=await import('../runtime/host-ipc.mjs');
  const {file,dir:workspace,dataDir,base}=await scoped(t,'doc',example('doc')),previous=process.env.TERN_OFFICE_ENGINE_DIR;
  process.env.TERN_OFFICE_ENGINE_DIR=engine;
  let endpoint;
  try {
    const req={workspace,file,dataDir};
    const installDir=path.join(base,'installed-plugin'),originalCwd=process.cwd();await mkdir(installDir);
    let first,second;
    try{process.chdir(installDir);[first,second]=await Promise.all([openDocument(req),openDocument(req)]);}finally{process.chdir(originalCwd);}
    endpoint=await address({...req,workspace:await realpath(workspace),file:await realpath(file)});
    await rename(installDir,installDir+'-previous'); // a plugin update must work while either browser stays open
    assert.match(first.url,/^http:\/\/[a-f0-9]{32}\.localhost:\d+\/launch\/[A-Za-z0-9_-]{43}$/);
    const a=new URL(first.url),b=new URL(second.url);assert.equal(a.origin,b.origin);assert.notEqual(a.pathname,b.pathname);
    const opened=await request(a.origin,a.pathname);const cookie=opened.headers['set-cookie'][0].split(';')[0];
    const page=await request(a.origin,'/','GET',{cookie});assert.equal(page.status,200);
    const asset=page.body.toString().match(/src="\.?(\/assets\/[^"]+\.js)"/)[1];
    assert.equal((await request(a.origin,asset,'HEAD',{cookie})).status,200);
    assert.equal((await request(a.origin,asset,'HEAD')).status,403);
    const doc=JSON.parse((await request(a.origin,'/api/snapshot','GET',{cookie})).body);assert.match(doc.snapshot.body.dataStream,/Before/);
  } finally {
    try{if(endpoint)await rpc(endpoint,{op:'direct-close'});}finally{if(previous===undefined)delete process.env.TERN_OFFICE_ENGINE_DIR;else process.env.TERN_OFFICE_ENGINE_DIR=previous;}
  }
});

test('conditional formatting and scalar data survive inert import of a sheet with OLE and an external formula',{skip:!engine},async t=>{
  const book=unpack(example('sheet')),sheet='xl/worksheets/sheet1.xml';
  const markup=contents(book.get(sheet)).toString().replace('</row>','<c r="B1"><f>WEBSERVICE("https://invalid.example/never")</f><v>9</v></c></row>').replace('</worksheet>','<conditionalFormatting sqref="A1"><cfRule type="cellIs" priority="1" operator="greaterThan"><formula>0</formula></cfRule></conditionalFormatting><oleObjects><oleObject progId="Package"/></oleObjects></worksheet>');
  book.set(sheet,member(sheet,markup));
  book.set('xl/embeddings/oleObject1.bin',member('xl/embeddings/oleObject1.bin','Private binary'));
  const rel='xl/worksheets/_rels/sheet1.xml.rels';book.set(rel,member(rel,rels(relation('rIdObj','oleObject','../embeddings/oleObject1.bin'))));
  const source=pack(book.values()),{doc,file,sdk}=await scoped(t,'sheet',source);
  const projected=unpack(prepareOffice(source,'sheet',sdk.SaxesParser).bytes);
  assert.match(contents(projected.get(sheet)).toString(),/<conditionalFormatting/);assert.doesNotMatch(contents(projected.get(sheet)).toString(),/oleObject|WEBSERVICE|invalid\.example/);
  assert.ok(!projected.has('xl/embeddings/oleObject1.bin'));
  const s=await doc.snapshot(),row=s.snapshot.sheets[s.snapshot.sheetOrder[0]].cellData[0];assert.equal(s.canSave,false);
  assert.equal(Number(row[0].v),42);assert.equal(Number(row[1].v),9);assert.ok(!row[1].f);
  await assert.rejects(doc.save(s),{code:'COPY_ONLY'});assert.deepEqual(await readFile(file),source);
});
