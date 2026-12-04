import { crc32, deflateRawSync, inflateRawSync } from 'node:zlib';
import { demand } from './host-scope.mjs';

export const fileLimit = 50 * 1024 * 1024;
const expandedLimit = 192 * 1024 * 1024;
const decoder = new TextDecoder('utf-8', {fatal:true});
const valid = condition => demand(condition, 'Office 压缩包结构或数据校验无效。请用 Word、Excel 或 WPS 另存为新文件后重试。', 'INVALID_OFFICE');

// Read only canonical ordinary OPC ZIPs; never extract a member to disk. Verify each
// local header against the directory. Repack before Exchange so neither hidden local
// entries nor discarded embedded binaries can reach a second parser.
export function unpack(bytes) {
  demand(bytes.length<=fileLimit,'Office 压缩包超过 50 MiB 读取上限。','FILE_TOO_LARGE');
  let end = bytes.length - 22;
  for (const first = Math.max(0, end - 65535); ; end--) {
    valid(end >= first);
    if (bytes.readUInt32LE(end) === 0x06054b50 && end + 22 + bytes.readUInt16LE(end+20) === bytes.length) break;
  }
  const count = bytes.readUInt16LE(end+10), entries = new Map(), seen = new Set();
  let i = bytes.readUInt32LE(end+16), total = 0;
  valid(!bytes.readUInt32LE(end+4) && count === bytes.readUInt16LE(end+8) && i + bytes.readUInt32LE(end+12) === end);
  demand(count<=8192,'Office 压缩包超过 8192 项读取上限。','FILE_TOO_LARGE');
  const central = i;
  for (let n=0;n<count;n++) {
    valid(i+46 <= end && bytes.readUInt32LE(i) === 0x02014b50);
    const flags=bytes.readUInt16LE(i+8), method=bytes.readUInt16LE(i+10), crc=bytes.readUInt32LE(i+16), compressed=bytes.readUInt32LE(i+20), length=bytes.readUInt32LE(i+24), nl=bytes.readUInt16LE(i+28), xl=bytes.readUInt16LE(i+30), cl=bytes.readUInt16LE(i+32), p=bytes.readUInt32LE(i+42);
    demand(!(flags & 0x41),'高级编辑器不能读取加密的 Office 压缩包，请另存为未加密副本。','INVALID_OFFICE');
    demand([0,8].includes(method),'不支持此 Office 文件的 ZIP 压缩方式，请用 Word、Excel 或 WPS 另存为新文件。','INVALID_OFFICE');
    valid(nl>0 && nl<=1024 && i+46+nl+xl+cl<=end && !(flags & ~0x80e) && p+30<=central && bytes.readUInt32LE(p)===0x04034b50 && bytes.readUInt16LE(p+6)===flags && bytes.readUInt16LE(p+8)===method && bytes.readUInt16LE(p+26)===nl);
    const raw=bytes.subarray(i+46,i+46+nl), name=decoder.decode(raw), start=p+30+nl+bytes.readUInt16LE(p+28);
    valid(bytes.subarray(p+30,p+30+nl).equals(raw) && start+compressed<=central);
    // Some Windows writers mix separators on empty directory markers. These are
    // not OPC parts: validate and discard them, never rewrite an actual part name.
    const directory=/[\\/]$/.test(name);
    const key=directory?name.replaceAll('\\','/'):name;
    const segments=(directory?key.slice(0,-1):key).split('/');
    demand(!/[\\:%?#\x00-\x1f]/.test(key) && segments.every(s=>s && s!=='.' && s!=='..'),'Office 压缩包中存在不支持的部件路径。','INVALID_OFFICE');
    const id=key.toLowerCase();valid(!seen.has(id));seen.add(id);
    total+=length;
    demand(length<=64*1024*1024 && total<=expandedLimit,'Office 解压数据超过读取上限（单项 64 MiB，合计 192 MiB）。','FILE_TOO_LARGE');
    if(directory)valid(length===0 && crc===0 && (method!==0 || compressed===0));
    else entries.set(name,{name,length,method,crc,compressed:bytes.subarray(start,start+compressed)});
    i+=46+nl+xl+cl;
  }
  valid(i===end); return entries;
}
export function contents(e) {
  const data=e.method===0 ? e.compressed : inflateRawSync(e.compressed,{maxOutputLength:Math.max(1,e.length)});
  valid(data.length===e.length && crc32(data)===e.crc); return data;
}
export function member(name, data) {
  if (typeof data==='string') data=Buffer.from(data);
  return {name,length:data.length,method:8,crc:crc32(data),compressed:deflateRawSync(data,{level:3})};
}
export function pack(entries) {
  const body=[], directory=[]; let pos=0, dirSize=0;
  for (const e of entries) {
    const name=Buffer.from(e.name), local=Buffer.alloc(30+name.length), cd=Buffer.alloc(46+name.length);
    local.writeUInt32LE(0x04034b50); local.writeUInt16LE(20,4); local.writeUInt16LE(0x800,6); local.writeUInt16LE(e.method,8); local.writeUInt32LE(e.crc,14); local.writeUInt32LE(e.compressed.length,18); local.writeUInt32LE(e.length,22); local.writeUInt16LE(name.length,26); name.copy(local,30);
    cd.writeUInt32LE(0x02014b50); cd.writeUInt16LE(20,4); local.copy(cd,6,4,28); cd.writeUInt32LE(pos,42); name.copy(cd,46);
    body.push(local,e.compressed); directory.push(cd); pos+=local.length+e.compressed.length; dirSize+=cd.length;
  }
  demand(directory.length<=8192 && pos+dirSize+22<=fileLimit,'转换后的 Office 压缩包超过 8192 项或 50 MiB 上限。','FILE_TOO_LARGE');
  const end=Buffer.alloc(22); end.writeUInt32LE(0x06054b50); end.writeUInt16LE(directory.length,8); end.writeUInt16LE(directory.length,10); end.writeUInt32LE(dirSize,12); end.writeUInt32LE(pos,16);
  return Buffer.concat([...body,...directory,end],pos+dirSize+22);
}
