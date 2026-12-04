// Node 22.19+ on Windows; no packages. Usage:
// node tests/bench_typing.mjs <engine-root> [--assets <built-editor-dir>] [--browser chrome|edge|<exe>] [--groups 1,18] [--profile] [--pixels] [--footnote] [--expect-worker] [--cell-ime]
// Use the same options for both versions. Generated DOCX sections have explicit page breaks;
// this benchmarks the shared SDK editor, not WebView2 hosting, binary DOC conversion, or startup.
// Compare baseline and candidate sequentially with --pixels: Event Timing measures the next
// presentation, while the three separate screencast samples specifically match changed text ink.
// Add --expect-worker on the candidate to require actual layout results, not merely a fetched script.
// --groups 4 --cell-ime uses two-paragraph table cells for IME → immediate End and Shift-End regressions.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { access, mkdtemp, readFile, realpath, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { parseArgs } from 'node:util';
import { documentSession } from '../runtime/direct-document.mjs';
import { editorServer } from '../runtime/direct-http.mjs';
import { contents, member, pack, unpack } from '../runtime/direct-zip.mjs';

const { positionals: [root], values } = parseArgs({allowPositionals:true, options:{assets:{type:'string'}, browser:{type:'string',default:'chrome'}, groups:{type:'string',default:'1,18'}, profile:{type:'boolean'}, pixels:{type:'boolean'}, footnote:{type:'boolean'}, 'expect-worker':{type:'boolean'}, 'cell-ime':{type:'boolean'}}});
assert(root, 'Provide the path to an installed engine.');
const module = path.resolve(root,'lib/direct-exchange.mjs'), assets = path.resolve(values.assets ?? path.join(root,'artifacts/editor'));
const groupCounts = values.groups.split(',').map(Number);
assert(groupCounts.every(n=>Number.isInteger(n) && n>=1 && n<=30), 'Use 1..30 groups.');
const exe = values.browser==='edge' ? path.join(process.env['ProgramFiles(x86)'],'Microsoft/Edge/Application/msedge.exe') : values.browser==='chrome' ? path.join(process.env.ProgramFiles,'Google/Chrome/Application/chrome.exe') : path.resolve(values.browser);
await Promise.all([exe,module,path.join(assets,'index.html')].map(p=>access(p)));
const dir = await mkdtemp(path.join(tmpdir(),'tern-typing-'));
const ctns='http://schemas.openxmlformats.org/package/2006/content-types', relns='http://schemas.openxmlformats.org/package/2006/relationships', ops='http://schemas.openxmlformats.org/officeDocument/2006/relationships';
const rel = (name,target) => `<Relationships xmlns="${relns}"><Relationship Id="r1" Type="${ops}/${name}" Target="${target}"/></Relationships>`;
const paragraph = text => `<w:p><w:r><w:t>${text}</w:t></w:r></w:p>`;
function fixture(n) {
  const main=n?'word/document.xml':'xl/workbook.xml';
  const parts={'_rels/.rels':rel('officeDocument',main),'[Content_Types].xml':`<Types xmlns="${ctns}"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/${main}" ContentType="application/vnd.openxmlformats-officedocument.${n?'wordprocessingml.document':'spreadsheetml.sheet'}.main+xml"/>${n?'':'<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>'}</Types>`};
  if(n) {
    let body='';
    for(let i=1;i<=n;i++) {
      if(i!==1) body+='<w:p><w:r><w:br w:type="page"/></w:r></w:p>';
      body+=paragraph(`Section ${i}  对比输入与排版测试`);
      for(let j=0;j<5;j++) body+=paragraph(`第${j+1}段　`+'采样记录与审阅：各组逐项核对表格，保留原始资料供下一次检查。'.repeat(3));
      body+='<w:tbl><w:tblPr><w:tblW w:w="8700" w:type="dxa"/></w:tblPr><w:tblGrid>'+'<w:gridCol w:w="2900"/>'.repeat(3)+'</w:tblGrid>';
      for(let r=1;r<=4;r++) {
        body+='<w:tr>';
        for(let c=1;c<=3;c++) {
          const second=values['cell-ime'] && i===1 && r===1 && c<=2?paragraph(c===1?'第二段原文':'邻行保留'):'';
          body+=`<w:tc><w:tcPr><w:tcW w:w="2900" w:type="dxa"/></w:tcPr>${paragraph(`表格-${i}-${r}-${c} 审阅记录`)}${second}</w:tc>`;
        }
        body+='</w:tr>';
      }
      body+='</w:tbl>'+paragraph(`末段 ${i}  对照记录。`);
    }
    if(values.footnote){
      parts['[Content_Types].xml']=parts['[Content_Types].xml'].replace('</Types>','<Override PartName="/word/footnotes.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml"/></Types>');
      parts['word/_rels/document.xml.rels']=rel('footnotes','footnotes.xml');
      parts['word/footnotes.xml']='<w:footnotes xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:footnote w:id="1"><w:p><w:r><w:footnoteRef/></w:r><w:r><w:t>注释保留</w:t></w:r></w:p></w:footnote></w:footnotes>';
      body=body.replace('</w:p>','<w:r><w:footnoteReference w:id="1"/></w:r></w:p>');
    }
    parts[main]=`<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>${body}<w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:bottom="1440" w:left="1440" w:right="1440"/></w:sectPr></w:body></w:document>`;
  } else {
    const ns='http://schemas.openxmlformats.org/spreadsheetml/2006/main';
    parts[main]=`<workbook xmlns="${ns}" xmlns:r="${ops}"><sheets><sheet name="Bench" sheetId="1" r:id="r1"/></sheets></workbook>`;
    parts['xl/_rels/workbook.xml.rels']=rel('worksheet','worksheets/sheet1.xml');
    parts['xl/worksheets/sheet1.xml']=`<worksheet xmlns="${ns}"><sheetData><row r="1"><c r="A1"><v>42</v></c><c r="B1"><v>314</v></c></row></sheetData></worksheet>`;
  }
  return pack(Object.entries(parts).map(([k,v])=>member(k,v)));
}

// Pipe CDP is private to this child process: there is no debug port and we never enumerate user tabs.
class Browser {
  pending=new Map(); listeners=new Map(); id=0;
  constructor(profile) {
    const child=this.child=spawn(exe,[`--user-data-dir=${profile}`,'--remote-debugging-pipe','--headless=new','--window-size=1280,900','--force-device-scale-factor=1','--no-first-run','--no-default-browser-check','--disable-background-networking','--disable-extensions','about:blank'],{stdio:['ignore','ignore','ignore','pipe','pipe'],windowsHide:true});
    this.exited=new Promise(resolve=>child.once('exit',resolve));
    child.once('exit',()=>{for(const [,{reject}] of this.pending) reject(new Error('Private browser exited'));this.pending.clear();});
    let chunk='';child.stdio[4].setEncoding('utf8').on('data',data=>{chunk+=data;let end;while((end=chunk.indexOf('\0'))!==-1) {const msg=JSON.parse(chunk.slice(0,end));chunk=chunk.slice(end+1);if(msg.id){const promise=this.pending.get(msg.id);if(promise){this.pending.delete(msg.id);if(msg.error)promise.reject(new Error(msg.error.message));else promise.resolve(msg.result);}}else this.listeners.get(msg.method)?.(msg);}});
  }
  send(method,params={},sessionId) { const id=++this.id; return new Promise((resolve,reject)=>{const t=setTimeout(()=>{this.pending.delete(id);reject(Error(`CDP timeout: ${method}`));},15000);this.pending.set(id,{resolve:value=>{clearTimeout(t);resolve(value);},reject:error=>{clearTimeout(t);reject(error);}});this.child.stdio[3].write(JSON.stringify({id,method,params,sessionId})+'\0');}); }
  async close() {try{await this.send('Browser.close');}catch{} await this.exited;}
}
async function until(fn) {const end=Date.now()+12000;let result;do{if((result=await fn()))return result;await sleep(32);}while(Date.now()<end);throw Error('Timed out waiting for browser state');}
function stats(xs) {const sorted=xs.toSorted((a,b)=>a-b);return {n:xs.length,median:sorted[Math.ceil(sorted.length/2)-1],p90:sorted[Math.ceil(sorted.length*.9)-1],samples:xs};}

// Capture actual compositor swaps in a separate set of keystrokes, not during the Event Timing run.
// Observe an inked patch of the first heading AFTER the caret: existing glyphs shift right as we type.
// Match the settled pixels for each keystroke to its FIRST swapped frame. A moved caret, dirty status
// or blank frame cannot satisfy this comparison. Decode frames only AFTER collection stops.
async function paintedGlyphs(send,js,letter,rect) {
  const frames=[],inputs=[];
  b.listeners.set('Page.screencastFrame',({params})=>{
    frames.push({time:params.metadata.timestamp*1000,image:params.data});
    void send('Page.screencastFrameAck',{sessionId:params.sessionId});
  });
  await js(`window.inkKeys=[];window.addEventListener('keydown',e=>{if(e.isTrusted && /^[xyz]$/.test(e.key))inkKeys.push(performance.timeOrigin+e.timeStamp)},true)`);
  await send('Page.startScreencast',{format:'png',maxWidth:1280,maxHeight:900,everyNthFrame:1});
  try {
    await until(()=>frames.length);
    for(const ch of 'xyz') {
      const start=frames.length;await letter(ch);await sleep(550);
      assert(frames.length>start,'Compositor did not deliver a frame');
      inputs.push({start,end:frames.length});
    }
  } finally {await send('Page.stopScreencast');b.listeners.delete('Page.screencastFrame');}
  const [x,y]=[Math.round(rect[0]+rect[2]/2-120),Math.round(rect[1]+118)],keys=await js('inkKeys');
  const digest=async data=>js(`(async()=>{const bytes=Uint8Array.from(atob('${data}'),s=>s.charCodeAt(0)),img=await createImageBitmap(new Blob([bytes],{type:'image/png'}));const ctx=new OffscreenCanvas(28,12).getContext('2d');ctx.drawImage(img,${x},${y},28,12,0,0,28,12);img.close();return Array.from(ctx.getImageData(0,0,28,12).data).join(',')})()`);
  const results=[];let prior=await digest(frames[inputs[0].start-1].image);
  for(const [i,{start,end}] of inputs.entries()){
    const group=frames.slice(start,end);const expected=await digest(group.at(-1).image);
    assert.notEqual(expected,prior,'Expected existing heading glyphs to shift in the sampled area');
    let match;for(const f of group)if(f.time>=keys[i] && await digest(f.image)===expected){match=f;break;}
    assert(match,'No swapped frame showed the settled glyphs after input');results.push(Math.round(match.time-keys[i]));prior=expected;
  }
  return results;
}

// Observe the SDK's real worker RPC without changing payloads or replacing the worker.
// In particular `initialize` alone does not show that typing was laid out in the worker.
function observeWorker(unitId) {
  const counts=window.benchWorker={scripts:[],requests:{},mutationBatches:0,publications:0,errors:[]};
  const seen=new WeakSet(),post=Worker.prototype.postMessage;
  window.Worker=new Proxy(Worker,{construct(target,args,newTarget){
    counts.scripts.push(new URL(args[0],location.href).pathname.split('/').pop());
    return Reflect.construct(target,args,newTarget);
  }});
  Worker.prototype.postMessage=function(message,...rest) {
    if(!seen.has(this)){
      seen.add(this);this.addEventListener('message',({data})=>{
        const result=data?.data?.step??data?.data;
        if(result?.unitId===unitId && result.publication)counts.publications++;
        if(result?.unitId===unitId && result.progress?.complete && result.progress.pageCount)counts.pages=result.progress.pageCount;
        if(result?.fontProbe)counts.capabilities={protocol:result.protocolVersion,offscreenCanvas:result.offscreenCanvas,structuredClone:result.structuredClone};
        if(data?.error)counts.errors.push(String(data.error?.message??data.error));
      });this.addEventListener('error',e=>counts.errors.push(e.message));
    }
    if(message?.channel==='univer.docs-layout-worker'||['initialize','getCapabilities','createSession','startLayout','continueLayout','disposeSession'].includes(message?.method)){
      counts.requests[message.method]=(counts.requests[message.method]??0)+1;
      if(message.method==='startLayout' && message.args?.[0]?.unitId===unitId && message.args[0].mutations?.length)counts.mutationBatches++;
    }
    return post.call(this,message,...rest);
  };
}
const b=new Browser(path.join(dir,'profile'));
try {
  console.log(JSON.stringify({browser:await b.send('Browser.getVersion'),viewport:'1280x900x1',mode:'headless=new'}));
  for(const n of [...groupCounts,0]) await run(n);
} finally {await b.close();await rm(dir,{force:true,recursive:true,maxRetries:8,retryDelay:200});}

async function run(n) {
  const bytes=fixture(n),out=await mkdtemp(path.join(dir,'out-')),file=path.join(dir,`synthetic-${n}.${n?'docx':'xlsx'}`);
  await writeFile(file,bytes);
  const doc=await documentSession({file:await realpath(file),dataDir:dir},{module}), server=await editorServer(doc,assets);
  const {targetId}=await b.send('Target.createTarget',{url:'about:blank'});
  const {sessionId}=await b.send('Target.attachToTarget',{targetId,flatten:true});
  const send=(method,params)=>b.send(method,params,sessionId);
  const js=async expression=>{const r=await send('Runtime.evaluate',{expression,returnByValue:true,awaitPromise:true});if(r.exceptionDetails)throw Error(r.exceptionDetails.exception?.description??r.exceptionDetails.text);return r.result.value;};
  const key=async (key,code,virtual,text,modifiers=0)=>{const base={key,code,windowsVirtualKeyCode:virtual,modifiers};await send('Input.dispatchKeyEvent',{...base,type:'keyDown',text});await send('Input.dispatchKeyEvent',{...base,type:'keyUp'});};
  const letter=ch=>key(ch,'Key'+ch.toUpperCase(),ch.toUpperCase().charCodeAt(0),ch);
  const click=async(x,y,count=1)=>{await send('Input.dispatchMouseEvent',{type:'mouseMoved',x,y});for(let i=1;i<=count;i++){for(const type of ['mousePressed','mouseReleased'])await send('Input.dispatchMouseEvent',{type,x,y,button:'left',clickCount:i});}};
  try {
    await send('Page.enable');
    await send('Emulation.setDeviceMetricsOverride',{width:1280,height:900,deviceScaleFactor:1,mobile:false});
    const {snapshot:{id}}=await doc.snapshot();
    await send('Page.addScriptToEvaluateOnNewDocument',{source:`(${observeWorker.toString()})(${JSON.stringify(id)})`});
    await b.send('Browser.setDownloadBehavior',{behavior:'allowAndName',downloadPath:out,eventsEnabled:true});
    let download;b.listeners.set('Browser.downloadProgress',({params})=>{if(params.state==='completed')download=path.join(out,params.guid);});
    await send('Page.navigate',{url:server.launch()});
    await until(()=>js('document.querySelector("#editor")?.getAttribute("aria-busy")==="false"'));
    assert.equal(await js('document.querySelector("#copy").disabled'),false,await js('document.querySelector("#notice").innerText'));
    await js('document.fonts.ready.then(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))))');
    const rect=await until(()=>js(`(()=>{const boxes=[...document.querySelectorAll('canvas')].map(e=>e.getBoundingClientRect());const r=boxes.find(r=>r.width>500 && r.height>250);return r&&[r.x,r.y,r.width,r.height];})()`));
    await sleep(160);
    await click(n?rect[0]+rect[2]/2:rect[0]+78,n?rect[1]+125:rect[1]+42);
    if(n) {
      await key('Home','Home',36,undefined,2);
      await letter('w'); // warm editor selection, text shaping, and mutation callbacks before sampling
      await until(()=>js('document.querySelector("#status").textContent.includes("更改")'));
      await sleep(80);
      // Chromium Event Timing reports dispatch-to-presentation latency, quantized in 8ms increments.
      // Also measure a two-rAF boundary for uncensored observations, explicitly NOT exact presentation time.
      await js(`window.bench={events:[],frames:[]};new PerformanceObserver(list=>{for(const e of list.getEntries()) if(e.name==='keydown')bench.events.push([e.startTime,e.duration,e.processingEnd-e.processingStart,e.interactionId])}).observe({type:'event',durationThreshold:16});window.addEventListener('keydown',e=>{if(e.isTrusted && /^[a-z]$/.test(e.key)){const t=e.timeStamp;requestAnimationFrame(()=>requestAnimationFrame(()=>bench.frames.push([t,performance.now()-t])));}},true)`);
      const word='typebenchmark';
      for(const ch of word){const before=await js('bench.frames.length');await letter(ch);await until(()=>js(`bench.frames.length>${before}`));}
      await sleep(120);
      const {events,frames}=await js('bench');assert.equal(frames.length,word.length);
      // Entries below the API's 16ms reporting floor are left censored, not recorded as zero.
      const paints=frames.map(([t])=>events.find(e=>Math.abs(t-e[0])<.2)?.[1]??'unreported (16 ms floor)');
      console.log(JSON.stringify({fixture:`${n} groups`,eventTimingMs:paints.every(Number.isFinite)?stats(paints):{samples:paints},twoRafMs:stats(frames.map(x=>+x[1].toFixed(1))),processingMs:events.map(e=>+e[2].toFixed(1))}));
      if(values.footnote)console.log('Footnote document worker RPC after timed paragraph input:',JSON.stringify(await js('benchWorker')));
      if(values.pixels) console.log('Key → first swapped frame with changed heading glyphs (ms):',await paintedGlyphs(send,js,letter,rect));
      if(values.profile){await send('Profiler.enable');await send('Profiler.start');for(const ch of 'profiling')await letter(ch);const {profile}=await send('Profiler.stop');const sampled=profile.nodes.filter(x=>x.hitCount && !['(idle)','(program)'].includes(x.callFrame.functionName)).sort((a,b)=>b.hitCount-a.hitCount);console.log('CPU samples',sampled.slice(0,12).map(x=>[x.callFrame.functionName,x.hitCount,x.callFrame.url.split('/').pop(),x.callFrame.lineNumber+1,x.callFrame.columnNumber+1]));}
      await send('Input.imeSetComposition',{text:'拼音',selectionStart:2,selectionEnd:2});await send('Input.insertText',{text:'中文实测'});
      await key('End','End',35);
      await send('Input.insertText',{text:'撤销此项'});
      await key('z','KeyZ',90,undefined,2);
      await click(rect[0]+rect[2]/2-260,rect[1]+400);
      if(values['cell-ime']){
        await key('Home','Home',36);
        await send('Input.imeSetComposition',{text:'拼音',selectionStart:2,selectionEnd:2});
        await send('Input.insertText',{text:'新词'});
        // No frame wait: End must resolve against the just-committed glyphs in this line.
      }
      await key('End','End',35);
      await send('Input.insertText',{text:'单元校验'});
      if(values['cell-ime']){
        await click(rect[0]+rect[2]/2-70,rect[1]+400);
        await key('Home','Home',36);
        await send('Input.imeSetComposition',{text:'拼音',selectionStart:2,selectionEnd:2});
        await send('Input.insertText',{text:'核'});
        await key('End','End',35,undefined,8); // Shift-End selects the current line, not the next paragraph.
        await send('Input.insertText',{text:'替代'});
      }
    } else {
      await key('F2','F2',113);await key('End','End',35);await send('Input.insertText',{text:'SheetProof'});await key('Enter','Enter',13,'\r');
    }
    await until(()=>js('document.querySelector("#status").textContent.includes("更改")'));
    const [cx,cy]=await js('(()=>{const r=document.querySelector("#copy").getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()');await click(cx,cy);
    await until(async()=>download || (await js('document.querySelector("#status").innerText')==='下载失败' && assert.fail(await js('document.querySelector("#notice").innerText'))));
    const exported=unpack(await readFile(download));assert.deepEqual(await readFile(file),bytes,'Source must remain byte-identical after copy export');
    const worker=await js('window.benchWorker');assert(worker,'Worker observation not installed');assert.deepEqual(worker.errors,[]);
    console.log('Worker RPC',JSON.stringify(worker));
    if(!n)assert.equal(worker.mutationBatches,0,'Sheets should not use the Word layout worker for edits');
    else if(!values.footnote && values['expect-worker'])assert(worker.mutationBatches>0 && worker.publications>0,'Expected a real mutation batch and a published layout for this document');
    if(n){
      const xml=contents(exported.get('word/document.xml')).toString();
      const textIn=s=>[...s.matchAll(/<w:t\b[^>]*>([^<]*)<\/w:t>/g)].map(m=>m[1]).join('');
      const text=textIn(xml), cells=[...xml.matchAll(/<w:tc\b[^>]*>([\s\S]*?)<\/w:tc>/g)].map(m=>textIn(m[1]));
      assert(text.includes('wtypebenchmark'+(values.pixels?'xyz':'')+(values.profile?'profiling':'')+'中文实测'),'Export must retain all typed Latin and committed IME text in order');
      assert(!text.includes('拼音'),'Export must not retain IME preedit text');assert(!text.includes('撤销此项'),'Undo must remove later insertion');
      assert.equal((xml.match(/<w:tbl\b/g)??[]).length,n);assert.equal(cells.length,n*12);
      if(values.footnote){assert.match(xml,/<w:footnoteReference\b/);assert.match(contents(exported.get('word/footnotes.xml')).toString(),/注释保留/);}
      assert(cells[0].includes('单元校验'),'Expected user text inside the first table cell');
      if(values['cell-ime']){
        const rawCell=xml.match(/<w:tc\b[^>]*>([\s\S]*?)<\/w:tc>/)[1];
        const paragraphs=[...rawCell.matchAll(/<w:p\b[^>]*>([\s\S]*?)<\/w:p>/g)].map(m=>textIn(m[1]));
        assert.deepEqual(paragraphs,['新词表格-1-1-1 审阅记录单元校验','第二段原文'],'Immediate End after IME commit must target the current line end in the same cell');
        assert.equal(cells[1],'核替代邻行保留','Shift-End after IME commit must select exactly the rest of the current line in the neighboring cell');
      }
      for(let i=1;i<=n;i++)for(let r=1;r<=4;r++)for(let c=1;c<=3;c++){
        if(values['cell-ime'] && i===1 && r===1 && c===2)continue; // Deliberately replaced with Shift-End above.
        assert(cells[(i-1)*12+(r-1)*3+c-1].includes(`表格-${i}-${r}-${c} `));
      }
      console.log(`Export verified: Latin + composed Chinese, undo, edit inside a real cell, ${n} tables / ${n*12} original cells, source unchanged.`);
    }
    else {
      const xml=contents(exported.get('xl/worksheets/sheet1.xml')).toString(),ss=exported.get('xl/sharedStrings.xml');
      const shared=ss?[...contents(ss).toString().matchAll(/<si\b[^>]*>([\s\S]*?)<\/si>/g)].map(m=>m[1].replace(/<[^>]+>/g,'')):[];
      const value=address=>{
        const cell=[...xml.matchAll(/<c\b([^>]*)>([\s\S]*?)<\/c>/g)].find(([,attrs])=>attrs.includes(`r="${address}"`));
        assert(cell,`Missing exported cell ${address}`);const [,attrs,body]=cell,v=body.match(/<v>([^<]*)<\/v>/)?.[1];
        return /\bt="s"/.test(attrs)?shared[Number(v)]:v??body.replace(/<[^>]+>/g,'');
      };
      assert.equal(value('A1'),'42SheetProof');assert.equal(value('B1'),'314');
      console.log('Sheet: edited A1 and unchanged B1 verified in downloaded XLSX, source unchanged.');
    }
  } finally {b.listeners.delete('Browser.downloadProgress');await b.send('Target.closeTarget',{targetId});server.close();}
}
