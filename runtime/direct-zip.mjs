import { crc32, deflateRawSync, inflateRawSync } from 'node:zlib';
import { demand } from './host-scope.mjs';

export const fileLimit = 50 * 1024 * 1024;
const expandedLimit = 192 * 1024 * 1024;
const decoder = new TextDecoder('utf-8', {fatal:true});
const valid = condition => demand(condition, 'Office 压缩包损坏、加密或超过安全读取上限。', 'INVALID_OFFICE');

// Read only canonical ordinary OPC ZIPs; never extract a member to disk. Verify each
// local header against the directory. Repack before Exchange so neither hidden local
// entries nor discarded embedded binaries can reach a second parser.
export function unpack(bytes) {
  valid(bytes.length <= fileLimit);
  let end = bytes.length - 22;
  for (const first = Math.max(0, end - 65535); ; end--) {
    valid(end >= first);
    if (bytes.readUInt32LE(end) === 0x06054b50 && end + 22 + bytes.readUInt16LE(end+20) === bytes.length) break;
  }
  const count = bytes.readUInt16LE(end+10), entries = new Map(), seen = new Set();
  let i = bytes.readUInt32LE(end+16), total = 0;
  valid(!bytes.readUInt32LE(end+4) && count === bytes.readUInt16LE(end+8) && count <= 8192 && i + bytes.readUInt32LE(end+12) === end);
  const central = i;
  for (let n=0;n<count;n++) {
    valid(i+46 <= end && bytes.readUInt32LE(i) === 0x02014b50);
    const flags=bytes.readUInt16LE(i+8), method=bytes.readUInt16LE(i+10), crc=bytes.readUInt32LE(i+16), compressed=bytes.readUInt32LE(i+20), length=bytes.readUInt32LE(i+24), nl=bytes.readUInt16LE(i+28), xl=bytes.readUInt16LE(i+30), cl=bytes.readUInt16LE(i+32), p=bytes.readUInt32LE(i+42);
    valid(nl>0 && nl<=1024 && i+46+nl+xl+cl<=end && !(flags & ~0x80e) && [0,8].includes(method) && p+30<=central && bytes.readUInt32LE(p)===0x04034b50 && bytes.readUInt16LE(p+6)===flags && bytes.readUInt16LE(p+8)===method && bytes.readUInt16LE(p+26)===nl);
    const raw=bytes.subarray(i+46,i+46+nl), name=decoder.decode(raw), start=p+30+nl+bytes.readUInt16LE(p+28);
    valid(bytes.subarray(p+30,p+30+nl).equals(raw) && start+compressed<=central && !/[\\:%?#\x00-\x1f]/.test(name) && name.replace(/\/$/,'').split('/').every(s => s && s!=='.' && s!=='..') && !seen.has(name.toLowerCase()));
    seen.add(name.toLowerCase()); total+=length; valid(length<=64*1024*1024 && total<=expandedLimit);
    if (!name.endsWith('/')) entries.set(name,{name,length,method,crc,compressed:bytes.subarray(start,start+compressed)});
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
  valid(directory.length<=8192 && pos+dirSize+22<=fileLimit);
  const end=Buffer.alloc(22); end.writeUInt32LE(0x06054b50); end.writeUInt16LE(directory.length,8); end.writeUInt16LE(directory.length,10); end.writeUInt32LE(dirSize,12); end.writeUInt32LE(pos,16);
  return Buffer.concat([...body,...directory,end],pos+dirSize+22);
}
