import { posix } from 'node:path';
import { demand } from './host-scope.mjs';
import { contents, member, pack, unpack } from './direct-zip.mjs';

const typesNS='http://schemas.openxmlformats.org/package/2006/content-types';
const relsNS='http://schemas.openxmlformats.org/package/2006/relationships';
const officens='http://schemas.openxmlformats.org/officeDocument/2006/relationships';
const wordNS='http://schemas.openxmlformats.org/wordprocessingml/2006/main';
const sheetNS='http://schemas.openxmlformats.org/spreadsheetml/2006/main';
const mime={doc:'application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml',sheet:'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml'};
const reasons={active:'文档含外部引用、嵌入对象或其他活动内容，编辑器不会加载这些内容。',complex:'原文件含无法保证完整往返的格式、属性或高级功能。'};
const invalid=ok=>demand(ok,'文件不是受支持的普通 Office 文档，或其 XML/关系结构无效。','INVALID_OFFICE');
const decoder=new TextDecoder('utf-8',{fatal:true});
const images=/^(word|xl)\/media\/[A-Za-z0-9_ .-]+\.(png|jpe?g|gif|bmp|webp)$/i;
const basicPaths={doc:/^(?:word\/document\.xml|\[Content_Types\]\.xml|_rels\/\.rels)$/,sheet:/^(?:xl\/(?:workbook\.xml|sharedStrings\.xml|worksheets\/sheet\d+\.xml|_rels\/workbook\.xml\.rels)|\[Content_Types\]\.xml|_rels\/\.rels)$/};
const allowedParts={doc:/^word\/(?:document|styles(?:WithEffects)?|settings|fontTable|numbering|webSettings|header\d+|footer\d+|footnotes|endnotes|comments|theme\/theme\d+)\.xml$/i,sheet:/^xl\/(?:workbook|styles|sharedStrings|worksheets\/sheet\d+|theme\/theme\d+|drawings\/drawing\d+|charts\/chart\d+|tables\/table\d+|comments\d+)\.xml$/i};
const passiveMeta=/^docProps\/(?:app|core)\.xml$/;
const activePart=/(?:\b(?:vbaProject|activeX|externalLinks|connections|queryTables|embeddings|oleObject|macrosheets|dialogSheets|customUI|printerSettings)\b|\.(?:bin|vml|html?|xlam?|docm)$)/i;
const activeTag=/^(?:object|oleObjects?|OLEObject|control|controls|altChunk|subDoc|attachedTemplate|externalData|externalReferences?|externalBook|DDE|ddeLink|oleLink|legacyDrawing(?:HF)?|pict|binData|fldChar|instrText|delInstrText|fldSimple|hlinkClick|hlinkHover|hyperlink|webPublishItems?|queryTable|connections?|customXml|customXmlPr|script|iframe)$/i;
const relTypes=new Set('officeDocument worksheet sharedStrings styles stylesWithEffects settings fontTable numbering webSettings header footer footnotes endnotes comments theme drawing image chart table'.split(' '));
const simple={doc:new Set('document body p r t'.split(' ')),sheet:new Set('workbook sheets sheet worksheet sheetData row c v is t f sst si dimension'.split(' '))};
const sheetAttrs={sheet:['name','sheetId','id'],dimension:['ref'],row:['r'],c:['r','t'],sst:['count','uniqueCount']};
const safeFunctions=new Set('ABS AND AVERAGE AVERAGEIF AVERAGEIFS CEILING CHOOSE COLUMN COLUMNS CONCAT CONCATENATE COUNT COUNTA COUNTBLANK COUNTIF COUNTIFS DATE DAY EDATE EOMONTH EXACT FALSE FLOOR HLOOKUP IF IFERROR IFNA IFS INDEX INT ISBLANK ISERROR ISNUMBER LEFT LEN LOOKUP LOWER MATCH MAX MAXIFS MID MIN MINIFS MOD MONTH NOT OR POWER PRODUCT RIGHT ROUND ROUNDDOWN ROUNDUP ROW ROWS SQRT SUBTOTAL SUM SUMIF SUMIFS SUMPRODUCT SWITCH TEXT TEXTJOIN TRUE TRIM UPPER VLOOKUP XLOOKUP XMATCH YEAR'.split(' '));
function safeFormula(text) {
  // No external workbook selectors, DDE, URL functions, indirect names, macros or
  // plugin functions. A cached value remains visible when an untrusted formula is removed.
  if(text.length>8192)return false;
  const expr=text.replace(/"(?:[^"\r\n]|"")*"/g,'0')
    .replace(/'(?:[^'\\/:*?\[\]!|\r\n]|'')+'!|[\p{L}_][\p{L}\p{N}_.]*!/gu,'');
  if (/[^\sA-Z0-9_$.:+\-*/^&=<>(),%;]/i.test(expr)) return false;
  for(const m of expr.matchAll(/([A-Z_][A-Z_0-9.]*)\s*\(/gi)){
    if(!safeFunctions.has(m[1].toUpperCase().replace(/^_XLFN\./,'')))return false;
  }
  return true;
}
const relationshipSource=name=>name==='_rels/.rels'?'':name.replace(/(^|\/)\_rels\/([^/]+)\.rels$/,'$1$2');
function imageOk(name,b) {
  if (/\.png$/i.test(name)) return b.subarray(0,8).equals(Buffer.from('89504e470d0a1a0a','hex'));
  if (/\.jpe?g$/i.test(name)) return b[0]===255 && b[1]===216 && b[2]===255;
  if (/\.gif$/i.test(name)) return /^GIF8[79]a$/.test(b.toString('ascii',0,6));
  if (/\.bmp$/i.test(name)) return b.toString('ascii',0,2)==='BM';
  return b.toString('ascii',0,4)==='RIFF' && b.toString('ascii',8,12)==='WEBP';
}

// Build an inert import view. A positive, deliberately narrow OOXML profile grants
// whole-file replacement. All other readable content remains editable/exportable as a copy.
export function prepareOffice(bytes,kind,SaxesParser) {
  const entries=unpack(bytes), keep=new Set(), output=[];
  const main=kind==='doc'?'word/document.xml':'xl/workbook.xml';
  let reason='',mainType=false,mainRel=false;
  const mark=(active=false)=>{if (!reason || active) reason=active?reasons.active:reasons.complex;};
  for (const name of entries.keys()) {
    if (!basicPaths[kind].test(name)) mark();
    if (name==='[Content_Types].xml' || name==='_rels/.rels' || allowedParts[kind].test(name) || passiveMeta.test(name) || images.test(name) && name.startsWith(kind==='doc'?'word/':'xl/')) keep.add(name);
    else if (!name.endsWith('.rels')) mark(activePart.test(name));
  }
  for (const name of entries.keys()) if (/\/_rels\/[^/]+\.rels$/.test(name) && keep.has(relationshipSource(name))) keep.add(name);
  invalid(keep.has(main) && keep.has('[Content_Types].xml') && keep.has('_rels/.rels'));
  for (const name of [...keep]) if (images.test(name) && !imageOk(name,contents(entries.get(name)))) {keep.delete(name);mark(true);}
  for (const name of keep) {
    const entry=entries.get(name);
    if (images.test(name)) {output.push(entry);continue;}
    const text=decoder.decode(contents(entry));
    // Shared input handed to different XML parsers must have one unambiguous encoding.
    invalid(!/^<\?xml\b[^?]*\bencoding\s*=\s*(['"])(?!utf-8\1)[^'"]+\1/i.test(text));
    const parser=new SaxesParser({xmlns:true}), cuts=[], stack=[];
    let hidden=false,nodes=0;
    const types=name==='[Content_Types].xml',rels=name.endsWith('.rels');
    parser.on('doctype',()=>invalid(false)); parser.on('processinginstruction',()=>invalid(false));
    parser.on('opentag',n=>{
      invalid(++nodes<=2_000_000 && stack.length<256);
      const start=text.lastIndexOf('<',parser.position-1);
      let cut=false,unwrap=false,formula=false;
      const attr=k=>n.attributes[k]?.value;
      if (!stack.length) {
        if(types) invalid(n.uri===typesNS && n.local==='Types');
        if(rels) invalid(n.uri===relsNS && n.local==='Relationships');
        if(name===main) invalid(n.uri===(kind==='doc'?wordNS:sheetNS) && n.local===(kind==='doc'?'document':'workbook'));
      }
      if (stack.length && !hidden && types) {
        invalid(n.uri===typesNS && ['Override','Default'].includes(n.local));
        const ct=attr('ContentType') || '';
        if(n.local==='Override') {const part=(attr('PartName')||'').slice(1);if(part===main){invalid(!mainType && ct===mime[kind]);mainType=true;} cut=!keep.has(part);}
        else cut=!/^(?:xml|rels|png|jpg|jpeg|gif|bmp|webp)$/i.test(attr('Extension')||'');
      } else if (stack.length && !hidden && rels) {
        invalid(n.uri===relsNS && n.local==='Relationship');
        const t=attr('Target')||'',type=attr('Type')||'',role=type.slice(type.lastIndexOf('/')+1),src=relationshipSource(name);
        const safeType=(type===officens+'/'+role && relTypes.has(role)) || (type===officens+'/extended-properties' || type===relsNS+'/metadata/core-properties');
        const target=posix.normalize(t.startsWith('/')?t.slice(1):posix.join(posix.dirname(src),t));
        const external=attr('TargetMode')?.toLowerCase()==='external' || !t || /[\\%?:#\x00-\x1f]/.test(t) || t.startsWith('//');
        cut=external || !safeType || !keep.has(target);
        if (cut) mark(external || activePart.test(t) || /oleObject|package|attachedTemplate|vba|hyperlink/i.test(type));
        if (src==='' && role==='officeDocument') {invalid(!mainRel && !cut && target===main);mainRel=true;}
      } else if (!hidden && !rels && !types) {
        unwrap=n.uri===wordNS && ['hyperlink','fldSimple'].includes(n.local);
        cut=!unwrap && (activeTag.test(n.local) || Object.values(n.attributes).some(a=>/^(?:src|href|url|linkTarget)$/i.test(a.local)));
        if(cut || unwrap) mark(true);
        formula=kind==='sheet' && (n.local==='f' || /formula[012]?$/i.test(n.local) || n.local==='definedName');
        if (!reason && basicPaths[kind].test(name)) {
          if(n.uri!==(kind==='doc'?wordNS:sheetNS) || !simple[kind].has(n.local)) mark();
          else for(const a of Object.values(n.attributes)) {
            if(a.uri==='http://www.w3.org/2000/xmlns/' || a.uri==='http://www.w3.org/XML/1998/namespace' && a.local==='space') continue;
            if(kind==='sheet' && (sheetAttrs[n.local]||[]).includes(a.local) && (!a.uri || a.uri===officens && a.local==='id')) continue;
            mark();break;
          }
        }
      }
      if(unwrap){
        // Keep scoped namespace declarations and display text, never the link or field instruction.
        const ns=Object.values(n.attributes).filter(a=>a.uri==='http://www.w3.org/2000/xmlns/').map(a=>` ${a.name}="${a.value.replaceAll('&','&amp;').replaceAll('"','&quot;').replaceAll('<','&lt;')}"`).join('');
        cuts.push([start,parser.position,`<${n.name}${ns}${n.isSelfClosing?'/':''}>`]);
      }
      stack.push({local:n.local,start,cut,outer:hidden,formula,text:''}); hidden=hidden||cut;
    });
    const collect=value=>{const n=stack.at(-1);if(n?.formula && !hidden) n.text+=value;else if(!reason && !['t','v'].includes(n?.local) && value.trim())mark();};
    parser.on('text',collect);parser.on('cdata',collect);
    parser.on('comment',()=>mark());
    parser.on('closetag',()=>{
      const n=stack.pop();
      if(n.formula && !safeFormula(n.text)){n.cut=true;mark(true);}
      if(!n.outer && n.cut)cuts.push([n.start,parser.position]);
      hidden=n.outer;
    });
    try {parser.write(text).close();} catch(e){if(e.code==='INVALID_OFFICE')throw e;invalid(false);}
    if(cuts.length){let at=0;const parts=[];cuts.sort((a,b)=>a[0]-b[0] || b[1]-a[1]);for(const [s,e,value] of cuts){if(s<at)continue;parts.push(text.slice(at,s),value||'');at=e;}parts.push(text.slice(at));output.push(member(name,parts.join('')));} else output.push(entry);
  }
  invalid(mainRel && mainType);
  return {bytes:pack(output),canSave:!reason,reason};
}
