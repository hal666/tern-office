//! BIFF8 safety scanner and narrow byte-preserving cell patcher.

use super::{ioerr, u16at, u32at, Edits, Res, BIG, INVALID};
use std::{collections::{BTreeMap, HashMap, HashSet}, fs::File, io::{self, Read, Seek, SeekFrom, Write}};

const COPY: &str = "不能无损覆盖这种 XLS 记录，请另存为新的 .xlsx 工作簿";
fn record(b: &[u8], at: usize) -> Res<(u16, &[u8], usize)> { let end = at + 4 + u16at(b, at + 2)? as usize; Ok((u16at(b, at)?, b.get(at + 4..end).ok_or(INVALID)?, end)) }
fn allow(id: u16, d: &[u8]) -> bool {
    match id {
        0x19|0x12|0x63|0x13|0x1af|0x1bc|0xdd => d == [0, 0],
        0x809|0xe1|0xc1|0xe2|0x5c|0x42|0x161|0x13d|0x9c|0x40|0x8d|0x3d|0x22|0xe|0x1b7|0xda|0x31|0x41e|0xe0|0x293|0x160|0x85|0xfc|0xa|0xd|0xc|0xf|0x11|0x10|0x5f|0x80|0x225|0x81|0x200|0x2a|0x2b|0x82|0x1b|0x1a|0x14|0x15|0x83|0x84|0x26|0x27|0x28|0x29|0xa1|0x208|0xfd|0x27e|0x203|0x205|0xbe|0x201|0xbd|0xe5|0x23e|0x7d|0x92 => true,
        _ => false,
    }
}
struct Sheet { bound: usize, start: usize, name: String }
pub(super) struct Info { bytes: Vec<u8>, sheets: Vec<Sheet>, sst: Option<usize>, pub writable: bool }
pub(super) fn scan(f: &File) -> Res<Info> { scan_with(f, |_, _, _| {}) }
pub(super) fn scan_with(mut f: &File, mut formula: impl FnMut(usize, u16, u16)) -> Res<Info> {
    f.seek(SeekFrom::Start(0)).map_err(ioerr)?;
    let mut c = cfb::CompoundFile::open(f).map_err(ioerr)?;
    let name = if c.is_stream("Workbook") { "Workbook" } else { "Book" };
    let mut writable = name == "Workbook" && c.walk().all(|e| e.is_root() || e.is_stream() && e.name() == name);
    let mut stream = c.open_stream(name).map_err(ioerr)?;
    if stream.len() > 64 * 1024 * 1024 { return Err(BIG.into()); }
    let mut bytes = Vec::with_capacity(stream.len() as usize); stream.read_to_end(&mut bytes).map_err(ioerr)?;
    let b = bytes.as_slice();
    let (mut sheets, mut sst, mut at, mut names, mut starts) = (Vec::new(), None, 0, HashSet::new(), HashSet::new());
    let (typ, bof, _) = record(b, 0)?; if typ != 0x809 { return Err(INVALID.into()); }
    let biff8 = u16at(bof, 0)? == 0x0600; writable &= biff8 && u16at(bof, 2)? == 5;
    let (mut strings, mut expanded, mut count) = (Vec::new(), 0u64, 0usize);
    loop {
        let (id, d, end) = record(b, at)?; count += 1; if count > 1_000_000 { return Err(BIG.into()); } writable &= allow(id, d);
        if id == 0x2f { return Err("不能读取加密的 XLS 工作簿".into()); }
        if id == 0xfc { if sst.replace(at).is_some() { return Err(INVALID.into()); } strings = super::sst::lengths(d, &b[end..])?; }
        if id == 0x85 {
            let start = u32at(d, 0)? as usize; if !starts.insert(start) || sheets.len() >= 1024 { return Err(INVALID.into()); }
            let mut name = String::new();
            if biff8 {
                let (n, wide) = (*d.get(6).ok_or(INVALID)? as usize, *d.get(7).ok_or(INVALID)?);
                if wide > 1 || n > 31 { return Err(INVALID.into()); }
                let raw = d.get(8..8 + n * (wide as usize + 1)).ok_or(INVALID)?;
                name = if wide == 0 { raw.iter().map(|&v| char::from(v)).collect() }
                    else { String::from_utf16(&raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()).map_err(|_| INVALID)? };
                if !names.insert(name.to_lowercase()) { return Err(INVALID.into()); }
                writable &= d[4] == 0 && d[5] == 0;
            }
            sheets.push(Sheet { bound: at, start, name });
        }
        at = end; if id == 0xa { break; }
    }
    let mut total = 0u64;
    let mut sheet_starts: Vec<_> = sheets.iter().enumerate().map(|(i, s)| (s.start, i)).collect(); sheet_starts.sort_unstable();
    for (si, &(start, book_index)) in sheet_starts.iter().enumerate() {
        if start < at { return Err(INVALID.into()); } writable &= start == at; at = start;
        let (id, d, _) = record(b, at)?; if id != 0x809 { return Err(INVALID.into()); } writable &= u16at(d, 2)? == 0x10;
        let (mut depth, mut minr, mut minc, mut maxr, mut maxc) = (0, u16::MAX, u16::MAX, 0, 0);
        loop {
            let (id, d, end) = record(b, at)?; writable &= allow(id, d); count += 1; if count > 1_000_000 { return Err(BIG.into()); }
            if id == 0x809 { depth += 1; writable &= depth == 1; } if id == 0x2f { return Err("不能读取加密的 XLS 工作簿".into()); }
            expanded += match id { 0xfd => u64::from(*strings.get(u32at(d, 6)? as usize).ok_or(INVALID)?), 0x204 | 0xd6 => 3 * u64::from(u16at(d, 6)?), 0x207 => 3 * u64::from(u16at(d, 0)?), _ => 0 };
            if expanded > 64 * 1024 * 1024 { return Err(BIG.into()); }
            if matches!(id, 0x203|0x204|0xd6|0x205|0x27e|0xfd|0xbd|0x6) {
                let (r, c) = (u16at(d, 0)?, u16at(d, 2)?); let last = if id == 0xbd { u16at(d, d.len().checked_sub(2).ok_or(INVALID)?)? } else { c };
                if id == 0x6 { formula(book_index, r, c); }
                if last < c || last > 255 { return Err(INVALID.into()); }
                minr = minr.min(r); minc = minc.min(c); maxr = maxr.max(r); maxc = maxc.max(last);
            } else if id == 0x207 { minr = 0; minc = 0; }
            at = end; if id == 0xa { depth -= 1; if depth == 0 { break; } }
            if sheet_starts.get(si + 1).is_some_and(|p| at >= p.0) { return Err(INVALID.into()); }
        }
        if minr <= maxr { total += (1 + u64::from(maxr - minr)) * (1 + u64::from(maxc - minc)); if total > 2_000_000 { return Err(BIG.into()); } }
    }
    writable &= b[at..].iter().all(|&v| v == 0);
    Ok(Info { bytes, sheets, sst, writable })
}
fn text_items(data: &[u8]) -> Res<Vec<std::ops::Range<usize>>> {
    let count = u32at(data, 4)? as usize; if count > data.len() / 3 { return Err(COPY.into()); }
    let (mut p, mut items) = (8, Vec::with_capacity(count));
    for _ in 0..count {
        let (n, flag) = (u16at(data, p)? as usize, *data.get(p + 2).ok_or(INVALID)?); if flag > 1 { return Err(COPY.into()); }
        let end = p + 3 + n * (flag as usize + 1); data.get(p..end).ok_or(INVALID)?; items.push(p..end); p = end;
    }
    if p != data.len() { return Err(COPY.into()); } Ok(items)
}
fn numeric(s: &str) -> Res<f64> { if !super::super::sheet::ordinary(s) { return Err(COPY.into()); } s.parse().map_err(|_| COPY.into()) }
fn rk(v: f64) -> Res<u32> {
    for (n, flag) in [(v, 0), (v * 100., 1)] {
        if flag == 1 && n / 100. != v { continue; }
        if n.fract() == 0. && (-536870912. ..=536870911.).contains(&n) { return Ok(((n as i32 as u32) << 2) | 2 | flag); }
        if n.to_bits() & 0x3ffffffff == 0 { return Ok((n.to_bits() >> 32) as u32 | flag); }
    }
    Err(COPY.into())
}
impl Info {
    pub fn patch(mut self, mut src: &File, out: &mut File, mut changes: Edits) -> Res<()> {
        if !self.writable { return Err(COPY.into()); }
        let (mut text_changes, mut seen) = (BTreeMap::new(), HashMap::new());
        for s in &self.sheets {
            let (mut target, mut at) = (changes.remove(s.name.as_str()).unwrap_or_default(), s.start);
            loop {
                let (id, d, end) = record(&self.bytes, at)?;
                if matches!(id, 0xfd | 0x203 | 0x27e | 0xbd) {
                    let (row, col) = (u32::from(u16at(d, 0)?) + 1, u32::from(u16at(d, 2)?) + 1);
                    let k = if id == 0xbd { d.len().checked_sub(6).ok_or(INVALID)? / 6 } else { 1 };
                    if id == 0xfd { *seen.entry(u32at(d, 6)? as usize).or_insert(0u32) += 1; }
                    for off in 0..k {
                        let Some(text) = target.remove(&(row, col + off as u32)) else { continue };
                        let val = at + 10 + off * 6;
                        match id {
                            0xfd => if text_changes.insert(u32at(&self.bytes, val)? as usize, text).is_some() { return Err(COPY.into()); },
                            0x203 => self.bytes.get_mut(val..val + 8).ok_or(INVALID)?.copy_from_slice(&numeric(text)?.to_le_bytes()),
                            _ => self.bytes.get_mut(val..val + 4).ok_or(INVALID)?.copy_from_slice(&rk(numeric(text)?)?.to_le_bytes()),
                        }
                    }
                }
                at = end; if id == 0xa { break; }
            }
            if !target.is_empty() { return Err(COPY.into()); }
        }
        if !changes.is_empty() { return Err(INVALID.into()); }
        if !text_changes.is_empty() {
            let pos = self.sst.ok_or(COPY)?; let (_, data, end) = record(&self.bytes, pos)?;
            let mut updated = data[..8].to_vec();
            for (i, range) in text_items(data)?.iter().enumerate() {
                if let Some(text) = text_changes.remove(&i) {
                    if seen.get(&i) != Some(&1) { return Err(COPY.into()); }
                    updated.extend_from_slice(&(text.encode_utf16().count() as u16).to_le_bytes()); updated.push(1);
                    for c in text.encode_utf16() { updated.extend_from_slice(&c.to_le_bytes()); }
                } else { updated.extend_from_slice(&data[range.clone()]); }
            }
            if !text_changes.is_empty() || updated.len() > 8224 { return Err(COPY.into()); }
            let delta = updated.len() as isize - data.len() as isize;
            for s in &self.sheets { let t = s.start.checked_add_signed(delta).ok_or(INVALID)? as u32; self.bytes[s.bound + 4..s.bound + 8].copy_from_slice(&t.to_le_bytes()); }
            self.bytes[pos + 2..pos + 4].copy_from_slice(&(updated.len() as u16).to_le_bytes()); self.bytes.splice(pos + 4..end, updated);
        }
        src.seek(SeekFrom::Start(0)).map_err(ioerr)?; io::copy(&mut src, &mut *out).map_err(ioerr)?; out.seek(SeekFrom::Start(0)).map_err(ioerr)?;
        let mut c = cfb::CompoundFile::open(out).map_err(ioerr)?; let mut s = c.open_stream("Workbook").map_err(ioerr)?;
        s.set_len(self.bytes.len() as u64).map_err(ioerr)?; s.write_all(&self.bytes).map_err(ioerr)?; s.flush().map_err(ioerr)?; drop(s); c.flush().map_err(ioerr)
    }
}
