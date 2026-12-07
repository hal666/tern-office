import { posix } from 'node:path';
import { demand } from './host-scope.mjs';
import { contents, member, pack, unpack } from './direct-zip.mjs';

const typesNS = 'http://schemas.openxmlformats.org/package/2006/content-types', relsNS = 'http://schemas.openxmlformats.org/package/2006/relationships';
const officens = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships', wordNS = 'http://schemas.openxmlformats.org/wordprocessingml/2006/main', sheetNS = 'http://schemas.openxmlformats.org/spreadsheetml/2006/main';
const xmlNS = 'http://www.w3.org/XML/1998/namespace', xmlnsNS = 'http://www.w3.org/2000/xmlns/';
const mime = { doc: 'application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml', sheet: 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml' };
const reasons = { active: '文档含外部引用、嵌入对象或其他活动内容，编辑器不会加载这些内容。', complex: '原文件含无法保证完整往返的格式、属性或高级功能。' };
const invalid = ok => demand(ok, '文件不是受支持的普通 Office 文档，或其 XML/关系结构无效。', 'INVALID_OFFICE');
const decoder = new TextDecoder('utf-8', { fatal: true }), pngSig = Buffer.from('89504e470d0a1a0a', 'hex');
const images = /^(word|xl)\/media\/[A-Za-z0-9_ .-]+\.(png|jpe?g|gif|bmp|webp)$/i, passiveMeta = /^docProps\/(?:app|core)\.xml$/;
const basicPaths = { doc: /^(?:word\/document\.xml|\[Content_Types\]\.xml|_rels\/\.rels)$/, sheet: /^(?:xl\/(?:workbook\.xml|sharedStrings\.xml|worksheets\/sheet\d+\.xml|_rels\/workbook\.xml\.rels)|\[Content_Types\]\.xml|_rels\/\.rels)$/ };
const allowedParts = { doc: /^word\/(?:document|styles(?:WithEffects)?|settings|fontTable|numbering|webSettings|header\d+|footer\d+|footnotes|endnotes|comments|theme\/theme\d+)\.xml$/i, sheet: /^xl\/(?:workbook|styles|sharedStrings|worksheets\/sheet\d+|theme\/theme\d+|drawings\/drawing\d+|charts\/chart\d+|tables\/table\d+|comments\d+)\.xml$/i };
const activePart = /(?:\b(?:vbaProject|activeX|externalLinks|connections|queryTables|embeddings|oleObject|macrosheets|dialogSheets|customUI|printerSettings)\b|\.(?:bin|vml|html?|xlam?|docm)$)/i;
const activeTags = new Set('object oleobject oleobjects control controls altchunk subdoc attachedtemplate externaldata externalreference externalreferences externalbook dde ddelink olelink legacydrawing legacydrawinghf pict bindata fldchar instrtext delinstrtext fldsimple hlinkclick hlinkhover hyperlink webpublishitem webpublishitems querytable connection connections customxml customxmlpr script iframe'.split(' '));
const linkAttrs = new Set(['src', 'href', 'url', 'linktarget']);
const relTypes = new Set('officeDocument worksheet sharedStrings styles stylesWithEffects settings fontTable numbering webSettings header footer footnotes endnotes comments theme drawing image chart table'.split(' '));
const simple = { doc: new Set('document body p r t'.split(' ')), sheet: new Set('workbook sheets sheet worksheet sheetData row c v is t f sst si dimension'.split(' ')) };
const sheetAttrs = { sheet: new Set(['name', 'sheetId', 'id']), dimension: new Set(['ref']), row: new Set(['r']), c: new Set(['r', 't']), sst: new Set(['count', 'uniqueCount']) };
const safeFns = new Set('ABS AND AVERAGE AVERAGEIF AVERAGEIFS CEILING CHOOSE COLUMN COLUMNS CONCAT CONCATENATE COUNT COUNTA COUNTBLANK COUNTIF COUNTIFS DATE DAY EDATE EOMONTH EXACT FALSE FLOOR HLOOKUP IF IFERROR IFNA IFS INDEX INT ISBLANK ISERROR ISNUMBER LEFT LEN LOOKUP LOWER MATCH MAX MAXIFS MID MIN MINIFS MOD MONTH NOT OR POWER PRODUCT RIGHT ROUND ROUNDDOWN ROUNDUP ROW ROWS SQRT SUBTOTAL SUM SUMIF SUMIFS SUMPRODUCT SWITCH TEXT TEXTJOIN TRUE TRIM UPPER VLOOKUP XLOOKUP XMATCH YEAR'.split(' '));
const relSource = n => n === '_rels/.rels' ? '' : n.replace(/(^|\/)\_rels\/([^/]+)\.rels$/, '$1$2');
function safeFormula(text) {
  if (text.length > 8192) return false;
  const expr = text.replace(/"(?:[^"\r\n]|"")*"/g, '0').replace(/'(?:[^'\\/:*?\[\]!|\r\n]|'')+'!|[\p{L}_][\p{L}\p{N}_.]*!/gu, '');
  if (/[^\sA-Z0-9_$.:+\-*/^&=<>(),%;]/i.test(expr)) return false;
  for (const m of expr.matchAll(/([A-Z_][A-Z_0-9.]*)\s*\(/gi)) if (!safeFns.has(m[1].toUpperCase().replace(/^_XLFN\./, ''))) return false;
  return true;
}
function imageOk(name, b) {
  if (/\.png$/i.test(name)) return b.subarray(0, 8).equals(pngSig);
  if (/\.jpe?g$/i.test(name)) return b[0] === 255 && b[1] === 216 && b[2] === 255;
  if (/\.gif$/i.test(name)) return /^GIF8[79]a$/.test(b.toString('ascii', 0, 6));
  if (/\.bmp$/i.test(name)) return b[0] === 66 && b[1] === 77;
  return b.toString('ascii', 0, 4) === 'RIFF' && b.toString('ascii', 8, 12) === 'WEBP';
}
export function prepareOffice(bytes, kind, SaxesParser) {
  const entries = unpack(bytes), keep = new Set(), output = [];
  const main = kind === 'doc' ? 'word/document.xml' : 'xl/workbook.xml', mainNS = kind === 'doc' ? wordNS : sheetNS, imgPre = kind === 'doc' ? 'word/' : 'xl/';
  let reason = '', mainType = false, mainRel = false;
  const mark = (active = false) => { if (!reason || active) reason = active ? reasons.active : reasons.complex; };
  for (const name of entries.keys()) {
    if (!basicPaths[kind].test(name)) mark();
    if (name === '[Content_Types].xml' || name === '_rels/.rels' || allowedParts[kind].test(name) || passiveMeta.test(name) || (images.test(name) && name.startsWith(imgPre))) keep.add(name);
    else if (!name.endsWith('.rels')) mark(activePart.test(name));
  }
  for (const name of entries.keys()) if (/\/_rels\/[^/]+\.rels$/.test(name) && keep.has(relSource(name))) keep.add(name);
  invalid(keep.has(main) && keep.has('[Content_Types].xml') && keep.has('_rels/.rels'));
  for (const name of [...keep]) if (images.test(name) && !imageOk(name, contents(entries.get(name)))) { keep.delete(name); mark(true); }
  for (const name of keep) {
    const entry = entries.get(name);
    if (images.test(name)) { output.push(entry); continue; }
    const text = decoder.decode(contents(entry));
    invalid(!/^<\?xml\b[^?]*\bencoding\s*=\s*(['"])(?!utf-8\1)[^'"]+\1/i.test(text));
    const parser = new SaxesParser({ xmlns: true }), cuts = [], stack = [];
    let hidden = false, nodes = 0;
    const types = name === '[Content_Types].xml', rels = name.endsWith('.rels'), isBasic = basicPaths[kind].test(name), simpleSet = simple[kind];
    parser.on('doctype', () => invalid(false)); parser.on('processinginstruction', () => invalid(false));
    parser.on('opentag', n => {
      invalid(++nodes <= 2_000_000 && stack.length < 256);
      const attrs = n.attributes, attr = k => attrs[k]?.value; let cut = false, unwrap = false, formula = false;
      if (!stack.length) { if (types) invalid(n.uri === typesNS && n.local === 'Types'); if (rels) invalid(n.uri === relsNS && n.local === 'Relationships'); if (name === main) invalid(n.uri === mainNS && n.local === (kind === 'doc' ? 'document' : 'workbook')); }
      if (stack.length && !hidden && types) {
        invalid(n.uri === typesNS && (n.local === 'Override' || n.local === 'Default'));
        if (n.local === 'Override') { const part = (attr('PartName') || '').slice(1); if (part === main) { invalid(!mainType && (attr('ContentType') || '') === mime[kind]); mainType = true; } cut = !keep.has(part); }
        else cut = !/^(?:xml|rels|png|jpg|jpeg|gif|bmp|webp)$/i.test(attr('Extension') || '');
      } else if (stack.length && !hidden && rels) {
        invalid(n.uri === relsNS && n.local === 'Relationship');
        const t = attr('Target') || '', type = attr('Type') || '', role = type.slice(type.lastIndexOf('/') + 1), src = relSource(name);
        const safeType = (type === officens + '/' + role && relTypes.has(role)) || type === officens + '/extended-properties' || type === relsNS + '/metadata/core-properties';
        const target = posix.normalize(t.startsWith('/') ? t.slice(1) : posix.join(posix.dirname(src), t));
        const ext = attr('TargetMode')?.toLowerCase() === 'external' || !t || /[\\%?:#\x00-\x1f]/.test(t) || t.startsWith('//');
        cut = ext || !safeType || !keep.has(target);
        if (cut) mark(ext || activePart.test(t) || /oleObject|package|attachedTemplate|vba|hyperlink/i.test(type));
        if (src === '' && role === 'officeDocument') { invalid(!mainRel && !cut && target === main); mainRel = true; }
      } else if (!hidden && !rels && !types) {
        unwrap = n.uri === wordNS && (n.local === 'hyperlink' || n.local === 'fldSimple');
        if (!unwrap) { cut = activeTags.has(n.local.toLowerCase()); if (!cut) for (const k in attrs) if (linkAttrs.has(attrs[k].local.toLowerCase())) { cut = true; break; } }
        if (cut || unwrap) mark(true);
        formula = kind === 'sheet' && (n.local === 'f' || n.local === 'definedName' || /formula[012]?$/i.test(n.local));
        if (!reason && isBasic) {
          if (n.uri !== mainNS || !simpleSet.has(n.local)) mark();
          else { const al = kind === 'sheet' ? sheetAttrs[n.local] : null; for (const k in attrs) { const a = attrs[k]; if (a.uri === xmlnsNS || (a.uri === xmlNS && a.local === 'space') || (al?.has(a.local) && (!a.uri || (a.uri === officens && a.local === 'id')))) continue; mark(); break; } }
        }
      }
      const start = (cut || unwrap || formula) ? text.lastIndexOf('<', parser.position - 1) : -1;
      if (unwrap) { let ns = ''; for (const k in attrs) { const a = attrs[k]; if (a.uri === xmlnsNS) ns += ` ${a.name}="${a.value.replaceAll('&', '&amp;').replaceAll('"', '&quot;').replaceAll('<', '&lt;')}"`; } cuts.push([start, parser.position, `<${n.name}${ns}${n.isSelfClosing ? '/' : ''}>`]); }
      stack.push({ local: n.local, start, cut, outer: hidden, formula, text: '' }); hidden = hidden || cut;
    });
    const collect = v => { const n = stack.at(-1); if (n?.formula && !hidden) n.text += v; else if (!reason && n?.local !== 't' && n?.local !== 'v' && v.trim()) mark(); };
    parser.on('text', collect); parser.on('cdata', collect); parser.on('comment', () => mark());
    parser.on('closetag', () => { const n = stack.pop(); if (n.formula && !safeFormula(n.text)) { n.cut = true; mark(true); } if (!n.outer && n.cut) cuts.push([n.start, parser.position]); hidden = n.outer; });
    try { parser.write(text).close(); } catch (e) { if (e.code === 'INVALID_OFFICE') throw e; invalid(false); }
    if (cuts.length) { let at = 0; const parts = []; cuts.sort((a, b) => a[0] - b[0] || b[1] - a[1]); for (const [s, e, v] of cuts) { if (s < at) continue; parts.push(text.slice(at, s), v || ''); at = e; } parts.push(text.slice(at)); output.push(member(name, parts.join(''))); }
    else output.push(entry);
  }
  invalid(mainRel && mainType);
  return { bytes: pack(output), canSave: !reason, reason };
}
