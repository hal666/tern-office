use super::*;
use quick_xml::{events::{BytesStart, Event}, Reader};
use std::{collections::HashSet, fs::File, io::{BufReader, BufWriter, Read, Seek}};
use zip::{CompressionMethod, ZipArchive, ZipWriter};

const CT: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
const PKG_REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const WORKBOOK: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml";
const WORKSHEET: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml";
const SST: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml";
const STYLES: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml";
const ACTIVE: &str = "含宏、数字签名、嵌入对象或外部数据的文件不能轻编辑，请使用 WPS 或 Office";
const BIG: &str = "文件超过轻编辑的安全上限，请使用 WPS 或 Office";
pub(super) const XML_LIMIT: u64 = 32 * 1024 * 1024;
pub(super) const CONTROL_LIMIT: u64 = 2 * 1024 * 1024;

pub(super) type Zip<'a> = ZipArchive<BufReader<&'a File>>;
pub(super) type Rels = HashMap<String, (String, String)>;
struct Meta { main: String, sheets: HashMap<String, String>, sst: Option<String>, styles: Option<String>, special: HashSet<String> }
pub(super) struct Book<'a> { zip: Zip<'a>, meta: Meta, text_styles: Option<Vec<bool>> }
pub(super) struct BookCheck<'a, R: Read + Seek> { zip: &'a mut ZipArchive<R>, meta: Meta }
pub(super) struct Directory<'a> { pub main: String, pub root: Rels, pub rels: Rels, special: HashSet<String>, types: HashMap<&'a str, &'a str>, defaults: HashMap<String, &'a str> }
impl Directory<'_> {
    pub fn content(&self, name: &str) -> Option<&str> { self.types.get(name).copied().or_else(|| self.defaults.get(&name.rsplit_once('.')?.1.to_ascii_lowercase()).copied()) }
}

#[inline] pub(super) fn has_pfx(e: &BytesStart, pfx: Option<&[u8]>) -> bool { e.name().prefix().as_ref().map(|p| p.as_ref()) == pfx }
pub(super) fn root_x_prefix(e: &BytesStart, expected_local: &[u8]) -> Option<Option<Vec<u8>>> {
    if e.local_name().as_ref() != expected_local { return None; }
    let pfx = e.name().prefix().map(|p| p.as_ref().to_vec());
    let mut key = Vec::with_capacity(6 + pfx.as_ref().map_or(0, Vec::len));
    key.extend_from_slice(b"xmlns"); if let Some(p) = &pfx { key.push(b':'); key.extend_from_slice(p); }
    e.attributes().flatten().any(|a| a.key.as_ref() == key.as_slice() && a.unescape_value().is_ok_and(|v| v == X)).then_some(pfx)
}

fn active(s: &str) -> bool {
    ["macroenabled","macrosheet","intlmacrosheet","vbaproject","vbadata","digital-signature","xmlsignature","_xmlsignatures","ms-officerdsig","activex","oleobject","/embeddings/","externallink","attachedtoolbars","customui","/controlprops","connections+xml","attachedtemplate","afchunk"].iter().any(|v| s.contains(v))
}
fn simple(s: &str) -> bool { !s.is_empty() && !s.contains(['\\',':','?','#','%']) && !s.chars().any(char::is_control) }
fn part_name(s: &str) -> bool { simple(s) && s.split('/').all(|p| !matches!(p, "" | "." | "..")) }
fn resolve(src: &str, target: &str) -> Res<String> {
    if !simple(target) { return Err(INVALID.into()); }
    let mut parts = Vec::new();
    let rel = if let Some(abs) = target.strip_prefix('/') { abs } else { if let Some((dir, _)) = src.rsplit_once('/') { parts.extend(dir.split('/')); } target };
    for p in rel.split('/') { match p { "" => return Err(INVALID.into()), "." => (), ".." => { parts.pop().ok_or(INVALID)?; } _ => parts.push(p) } }
    let name = parts.join("/"); if !part_name(&name) { return Err(INVALID.into()); } Ok(name)
}
pub(super) fn read_part<R: Read + Seek>(zip: &mut ZipArchive<R>, part: &str, limit: u64) -> Res<String> {
    let f = zip.by_name(part).map_err(ioerr)?; let size = f.size(); if size > limit { return Err(BIG.into()); }
    let mut s = String::with_capacity(size as usize);
    f.take(size + 1).read_to_string(&mut s).map_err(|e| format!("无法读取 UTF-8 XML 部件 {part}：{e}"))?;
    if s.len() as u64 != size { Err(INVALID.into()) } else { Ok(s) }
}
fn office_rel(kind: &str, role: &str) -> bool { kind.strip_prefix(R).and_then(|s| s.strip_prefix('/')) == Some(role) }
pub(super) fn unique(rels: &Rels, role: &str) -> Res<Option<String>> {
    let mut it = rels.values().filter(|(k, _)| office_rel(k, role));
    let first = it.next().map(|(_, t)| t.clone());
    if it.next().is_some() { Err(INVALID.into()) } else { Ok(first) }
}

pub(super) fn inspect_zip<R: Read + Seek, T>(zip: &mut ZipArchive<R>, ext: &str, load: impl FnOnce(&mut ZipArchive<R>, Directory<'_>) -> Res<T>) -> Res<T> {
    if zip.len() > 8192 || zip.decompressed_size().is_none_or(|n| n > 1024 * 1024 * 1024) { return Err(BIG.into()); }
    if zip.offset() != 0 || zip.has_duplicate_names() || zip.has_overlapping_entries().map_err(ioerr)? { return Err(INVALID.into()); }
    zip.validate_header_consistency().map_err(ioerr)?;
    let (mut names, mut rel_parts, mut bins, mut control_bytes) = (HashSet::new(), Vec::new(), Vec::new(), 0u64);
    for i in 0..zip.len() {
        let f = zip.by_index_raw(i).map_err(ioerr)?;
        let name = std::str::from_utf8(f.name_raw()).map_err(|_| INVALID)?; let lower = name.to_ascii_lowercase();
        if active(&lower) || [".exe",".dll",".xll",".xla",".vbs",".js"].iter().any(|v| lower.ends_with(v)) { return Err(ACTIVE.into()); }
        if lower.ends_with(".bin") { if ext != "docx" { return Err(ACTIVE.into()); } bins.push(name.to_owned()); }
        if !part_name(name.strip_suffix('/').unwrap_or(name)) || !names.insert(lower.clone()) || f.encrypted() || f.is_symlink() || !matches!(f.compression(), CompressionMethod::Stored | CompressionMethod::Deflated) { return Err(INVALID.into()); }
        if lower.ends_with(".rels") { control_bytes = control_bytes.saturating_add(f.size()); if control_bytes > 16 * 1024 * 1024 { return Err(BIG.into()); } rel_parts.push(name.to_owned()); }
    }
    let ct = read_part(zip, "[Content_Types].xml", CONTROL_LIMIT)?; let ct_doc = xml(&ct)?; let root = ct_doc.root_element();
    if !root.has_tag_name((CT, "Types")) { return Err(INVALID.into()); }
    let (mut types, mut defaults) = (HashMap::new(), HashMap::new());
    for n in children(root) {
        let value = n.attribute("ContentType").ok_or(INVALID)?; let lc = value.to_ascii_lowercase();
        if active(&lc) || lc.contains("sheetmetadata") || lc.contains("richvalue") || lc.contains("spreadsheetml.revision") { return Err(ACTIVE.into()); }
        if n.has_tag_name((CT, "Override")) {
            let part = n.attribute("PartName").and_then(|s| s.strip_prefix('/')).ok_or(INVALID)?;
            if !part_name(part) || zip.index_for_name(part).is_none() || types.insert(part, value).is_some() { return Err(INVALID.into()); }
        } else if n.has_tag_name((CT, "Default")) {
            if defaults.insert(n.attribute("Extension").ok_or(INVALID)?.to_ascii_lowercase(), value).is_some() { return Err(INVALID.into()); }
        } else { return Err(INVALID.into()); }
    }
    let content = |name: &str| types.get(name).copied().or_else(|| defaults.get(&name.rsplit_once('.')?.1.to_ascii_lowercase()).copied());
    if bins.iter().any(|part| content(part) != Some("application/vnd.openxmlformats-officedocument.wordprocessingml.printerSettings")) { return Err(ACTIVE.into()); }
    let (mut relationships, mut special) = (HashMap::<String, Rels>::new(), HashSet::new());
    for part in rel_parts {
        if content(&part) != Some("application/vnd.openxmlformats-package.relationships+xml") { return Err(INVALID.into()); }
        let source = if part == "_rels/.rels" { String::new() } else {
            let stem = part.strip_suffix(".rels").ok_or(INVALID)?;
            stem.rsplit_once("/_rels/").map_or_else(|| stem.strip_prefix("_rels/").ok_or(INVALID).map(str::to_owned), |(d, n)| Ok(format!("{d}/{n}")))?
        };
        if !source.is_empty() && zip.index_for_name(&source).is_none() { return Err(INVALID.into()); }
        let s = read_part(zip, &part, CONTROL_LIMIT)?; let d = xml(&s)?;
        if !d.root_element().has_tag_name((PKG_REL, "Relationships")) { return Err(INVALID.into()); }
        let (mut rels, mut ids) = (Rels::new(), HashSet::new());
        for n in children(d.root_element()) {
            if !n.has_tag_name((PKG_REL, "Relationship")) { return Err(INVALID.into()); }
            let (id, kind, target) = (n.attribute("Id").ok_or(INVALID)?, n.attribute("Type").ok_or(INVALID)?, n.attribute("Target").ok_or(INVALID)?);
            if id.is_empty() || !ids.insert(id) { return Err(INVALID.into()); }
            if active(&kind.to_ascii_lowercase()) || ext == "docx" && office_rel(kind, "package") { return Err(ACTIVE.into()); }
            match n.attribute("TargetMode") { Some("External") if office_rel(kind, "hyperlink") => continue, Some("External") => return Err(ACTIVE.into()), None | Some("Internal") => (), _ => return Err(INVALID.into()) }
            let target = resolve(&source, target)?; if zip.index_for_name(&target).is_none() { return Err(INVALID.into()); }
            if ["pivotTable","queryTable","table"].iter().any(|r| office_rel(kind, r)) { special.insert(source.clone()); }
            rels.insert(id.to_owned(), (kind.to_owned(), target));
        }
        if relationships.insert(source, rels).is_some() { return Err(INVALID.into()); }
    }
    let root = relationships.remove("").ok_or(INVALID)?;
    let main = unique(&root, "officeDocument")?.ok_or(INVALID)?;
    let rels = relationships.remove(&main).unwrap_or_default();
    load(zip, Directory { main, root, rels, special, types, defaults })
}

fn load_meta<R: Read + Seek>(zip: &mut ZipArchive<R>, dir: Directory<'_>) -> Res<Meta> {
    if dir.content(&dir.main) != Some(WORKBOOK) { return Err("文件内容不是普通 .xlsx 工作簿，修改扩展名不会转换格式".into()); }
    let (sst, styles) = (unique(&dir.rels, "sharedStrings")?, unique(&dir.rels, "styles")?);
    for (part, exp) in [(&sst, SST), (&styles, STYLES)] { if part.as_ref().is_some_and(|p| dir.content(p) != Some(exp)) { return Err(INVALID.into()); } }
    let s = read_part(zip, &dir.main, CONTROL_LIMIT)?; let d = xml(&s)?; let root = d.root_element();
    if !is(root, "workbook") { return Err(INVALID.into()); }
    for n in root.descendants().filter(Node::is_element) {
        if is(n, "workbookProtection") && n.attributes().any(|a| !matches!((a.name(), a.value()), ("lockStructure"|"lockWindows"|"lockRevision", "0"|"false")))
            || is(n, "fileSharing") || matches!(n.tag_name().name(), "AlternateContent" | "externalReferences") {
            return Err("受保护、共享或带兼容分支的工作簿不能轻编辑，请使用 WPS 或 Excel".into());
        }
    }
    let (mut sheets, mut names, mut parts) = (HashMap::new(), HashSet::new(), HashSet::new());
    for n in children(only(root, "sheets")?) {
        if !is(n, "sheet") { return Err(INVALID.into()); }
        let name = n.attribute("name").ok_or(INVALID)?;
        let (k, target) = dir.rels.get(n.attribute((R, "id")).ok_or(INVALID)?).ok_or(INVALID)?;
        if !names.insert(name.to_lowercase()) || !parts.insert(target) { return Err(INVALID.into()); }
        if office_rel(k, "worksheet") && dir.content(target) == Some(WORKSHEET) {
            if n.attribute("state").unwrap_or("visible") == "visible" { sheets.insert(name.to_owned(), target.clone()); }
        } else if !office_rel(k, "chartsheet") { return Err(INVALID.into()); }
    }
    if sheets.is_empty() { Err("没有可编辑的可见工作表".into()) } else { Ok(Meta { main: dir.main, sheets, sst, styles, special: dir.special }) }
}

fn check_editable<R: Read + Seek>(zip: &mut ZipArchive<R>, meta: &Meta) -> Res<()> {
    let mut reason = "没有可轻编辑的普通工作表，请使用 WPS 或 Excel".to_owned();
    let mut cands: Vec<(u64, &str)> = meta.sheets.values().filter(|p| !meta.special.contains(*p))
        .map(|p| (zip.index_for_name(p).and_then(|i| zip.by_index_raw(i).ok()).map_or(u64::MAX, |f| f.size()), p.as_str())).collect();
    cands.sort_unstable_by_key(|&(sz, _)| sz);
    for (_, part) in cands { match read_part(zip, part, XML_LIMIT).and_then(|s| sheet::eligible(&s)) { Ok(()) => return Ok(()), Err(e) => reason = e } }
    Err(reason)
}

fn read_shared_stream(s: &str, ids: &HashSet<usize>) -> Res<HashMap<usize, String>> {
    let mut r = Reader::from_str(s);
    let (mut depth, mut idx, mut in_si, mut in_t, mut t_seen, mut cur_id) = (0usize, 0usize, false, false, false, 0usize);
    let (mut pfx, mut buf, mut out) = (None::<Option<Vec<u8>>>, String::new(), HashMap::with_capacity(ids.len()));
    loop {
        let ev = r.read_event().map_err(|_| INVALID)?;
        match ev {
            Event::DocType(_) => return Err(INVALID.into()),
            Event::Start(ref e) | Event::Empty(ref e) => {
                let empty = matches!(ev, Event::Empty(_)); let ln = e.local_name(); let name = ln.as_ref();
                if depth == 0 { pfx = Some(root_x_prefix(e, b"sst").ok_or(INVALID)?); }
                else {
                    let is_x = has_pfx(e, pfx.as_ref().unwrap().as_deref());
                    if depth == 1 {
                        if !(is_x && name == b"si") { return Err(INVALID.into()); }
                        if ids.contains(&idx) {
                            if e.attributes().any(|a| a.is_ok_and(|a| a.key.as_ref() != b"xmlns" && !a.key.as_ref().starts_with(b"xmlns:"))) { return Err(INVALID.into()); }
                            if empty { out.insert(idx, String::new()); if out.len() == ids.len() { return Ok(out); } } else { in_si = true; cur_id = idx; t_seen = false; buf.clear(); }
                        }
                        idx += 1;
                    } else if in_si {
                        if depth == 2 && is_x && name == b"t" && !t_seen {
                            t_seen = true;
                            for a in e.attributes() { let k = a.map_err(|_| INVALID)?.key; if k.as_ref() != b"xml:space" && k.as_ref() != b"xmlns" && !k.as_ref().starts_with(b"xmlns:") { return Err(INVALID.into()); } }
                            if !empty { in_t = true; }
                        } else { return Err("此单元格含富文本、日期类型、布尔值、错误或特殊元数据，请使用 WPS 或 Excel 修改".into()); }
                    }
                }
                if !empty { depth += 1; }
            }
            Event::End(_) => {
                depth = depth.saturating_sub(1);
                if in_si && depth == 2 { in_t = false; }
                else if in_si && depth == 1 { in_si = false; out.insert(cur_id, sheet::decoded(std::mem::take(&mut buf))?); if out.len() == ids.len() { return Ok(out); } }
            }
            Event::Text(ref t) if in_si => { let txt = t.unescape().map_err(|_| INVALID)?; if in_t { buf.push_str(&txt); } else if !txt.trim().is_empty() { return Err(INVALID.into()); } }
            Event::CData(ref t) if in_si => { let txt = std::str::from_utf8(t).map_err(|_| INVALID)?; if in_t { buf.push_str(txt); } else if !txt.trim().is_empty() { return Err(INVALID.into()); } }
            Event::Comment(_) | Event::PI(_) if in_si => return Err(INVALID.into()),
            Event::Eof => break, _ => {}
        }
    }
    if out.len() == ids.len() { Ok(out) } else { Err(INVALID.into()) }
}

impl<'a, R: Read + Seek> BookCheck<'a, R> { pub(super) fn editable_sheet(&mut self) -> Res<()> { check_editable(self.zip, &self.meta) } }

impl<'a> Book<'a> {
    pub(super) fn open(file: &'a File) -> Res<Self> {
        let mut zip = ZipArchive::new(BufReader::new(file)).map_err(|e| format!("不是可编辑的未加密 .xlsx 文件：{e}"))?;
        let meta = inspect_zip(&mut zip, "xlsx", load_meta)?; Ok(Self { zip, meta, text_styles: None })
    }
    pub(super) fn open_zip<R: Read + Seek>(zip: &mut ZipArchive<R>) -> Res<BookCheck<'_, R>> { let meta = inspect_zip(zip, "xlsx", load_meta)?; Ok(BookCheck { zip, meta }) }
    pub(super) fn zip(&self) -> &Zip<'a> { &self.zip }
    pub(super) fn editable_sheet(&mut self) -> Res<()> { check_editable(&mut self.zip, &self.meta) }

    pub(super) fn inspect_cell(&mut self, name: &str, at: Coord) -> Res<String> {
        let part = self.meta.sheets.get(name).ok_or("工作表不存在、已隐藏或不是普通数据工作表")?.clone();
        if self.meta.special.contains(&part) { return Err("含结构化表、查询或数据透视表的工作表仅支持预览".into()); }
        let s = read_part(&mut self.zip, &part, XML_LIMIT)?;
        sheet::inspect_stream(&s, at, |idx| {
            let sst = read_part(&mut self.zip, self.meta.sst.as_deref().ok_or(INVALID)?, XML_LIMIT)?;
            read_shared_stream(&sst, &HashSet::from([idx]))?.remove(&idx).ok_or_else(|| INVALID.into())
        })
    }

    fn load_styles(&mut self) -> Res<Vec<bool>> {
        let Some(p) = &self.meta.styles else { return Ok(vec![false]); };
        let s = read_part(&mut self.zip, p, XML_LIMIT)?; let d = xml(&s)?; let root = d.root_element();
        if !is(root, "styleSheet") { return Err(INVALID.into()); }
        let mut ids = HashSet::from([49u32]);
        for n in children(root).filter(|n| is(*n, "numFmts")).flat_map(children) {
            if is(n, "numFmt") && n.attribute("formatCode") == Some("@") { ids.insert(n.attribute("numFmtId").and_then(|s| s.parse().ok()).ok_or(INVALID)?); }
        }
        let forced = |n: Node| -> Res<bool> { Ok(ids.contains(&n.attribute("numFmtId").unwrap_or("0").parse::<u32>().map_err(|_| INVALID)?) || matches!(n.attribute("quotePrefix"), Some("true" | "1"))) };
        let mut base = Vec::new();
        for n in children(root).filter(|n| is(*n, "cellStyleXfs")).flat_map(children) { if !is(n, "xf") { return Err(INVALID.into()); } base.push(forced(n)?); }
        let mut out = Vec::new();
        for n in children(only(root, "cellXfs")?) {
            if !is(n, "xf") { return Err(INVALID.into()); }
            let parent = n.attribute("xfId").map(|v| v.parse::<usize>()).transpose().map_err(|_| INVALID)?;
            out.push(forced(n)? || parent.and_then(|i| base.get(i)).copied().unwrap_or(false));
        }
        Ok(out)
    }

    pub(super) fn sheet(&mut self, name: &str, inputs: &Inputs) -> Res<(String, sheet::Plan)> {
        let part = self.meta.sheets.get(name).ok_or("工作表不存在、已隐藏或不是普通数据工作表")?.clone();
        if self.meta.special.contains(&part) { return Err("含结构化表、查询或数据透视表的工作表仅支持预览".into()); }
        if self.text_styles.is_none() { self.text_styles = Some(self.load_styles()?); }
        let styles = self.text_styles.as_deref().ok_or(INVALID)?;
        let s = read_part(&mut self.zip, &part, XML_LIMIT)?;
        let plan = sheet::plan(&s, inputs, styles, |ids| {
            let sst = read_part(&mut self.zip, self.meta.sst.as_deref().ok_or(INVALID)?, XML_LIMIT)?;
            read_shared_stream(&sst, ids)
        })?;
        Ok((part, plan))
    }

    pub(super) fn omit_sst_counts(&mut self, patches: &mut HashMap<String, Vec<Patch>>) -> Res<()> {
        let part = self.meta.sst.as_ref().ok_or(INVALID)?;
        let s = read_part(&mut self.zip, part, XML_LIMIT)?;
        let mut r = Reader::from_str(&s);
        let (end, empty) = loop { match r.read_event().map_err(|_| INVALID)? { Event::Start(_) => break (r.buffer_position() as usize, false), Event::Empty(_) => break (r.buffer_position() as usize, true), Event::Eof => return Err(INVALID.into()), _ => {} } };
        let stub = if empty { s[..end].to_owned() } else { format!("{}/>", &s[..end - 1]) };
        let d = xml(&stub)?;
        let p: Vec<_> = d.root_element().attributes().filter(|a| a.namespace().is_none() && matches!(a.name(), "count" | "uniqueCount")).map(|a| (a.range(), String::new())).collect();
        if !p.is_empty() { patches.insert(part.clone(), p); }
        Ok(())
    }

    pub(super) fn mark_recalc(&mut self, patches: &mut HashMap<String, Vec<Patch>>) -> Res<()> {
        let s = read_part(&mut self.zip, &self.meta.main, CONTROL_LIMIT)?; let d = xml(&s)?; let root = d.root_element();
        let mut p = Vec::new();
        if children(root).any(|n| is(n, "calcPr")) {
            let n = only(root, "calcPr")?; let mut add = String::new();
            for (key, val) in [("fullCalcOnLoad", "1"), ("forceFullCalc", "1"), ("calcCompleted", "0")] {
                if let Some(a) = n.attribute_node(key) { if a.value() != val { p.push((a.range_value(), val.into())); } } else { add.push_str(&format!(" {key}=\"{val}\"")); }
            }
            let pos = insertion(&s, n); if !add.is_empty() { p.push((pos..pos, add)); }
        } else {
            let pos = children(root).filter(|n| is(*n, "sheets") || is(*n, "functionGroups") || is(*n, "definedNames")).last().ok_or(INVALID)?.range().end;
            p.push((pos..pos, format!("<{}calcPr fullCalcOnLoad=\"1\" forceFullCalc=\"1\" calcCompleted=\"0\"/>", prefix(&s, root))));
        }
        if !p.is_empty() { patches.insert(self.meta.main.clone(), p); }
        Ok(())
    }

    pub(super) fn write(self, file: File, patches: HashMap<String, Vec<Patch>>) -> Res<File> {
        write_zip(self.zip, file, patches, |zip, name, mut p, out| { let s = read_part(zip, name, XML_LIMIT)?; apply(out, &s, &mut p) })
    }
}

pub(super) fn write_zip<T>(mut zip: Zip, mut file: File, mut parts: HashMap<String, T>, write: impl Fn(&mut Zip, &str, T, &mut ZipWriter<BufWriter<File>>) -> Res<()>) -> Res<File> {
    if parts.is_empty() { let mut src = zip.into_inner(); src.rewind().map_err(ioerr)?; std::io::copy(&mut src, &mut file).map_err(ioerr)?; return Ok(file); }
    let mut out = ZipWriter::new(BufWriter::new(file)); out.set_raw_comment(zip.comment().into()).map_err(ioerr)?;
    for i in 0..zip.len() {
        let f = zip.by_index_raw(i).map_err(ioerr)?; let part = std::str::from_utf8(f.name_raw()).map_err(|_| INVALID)?;
        if let Some(value) = parts.remove(part) { let (name, opts) = (part.to_owned(), f.options()); drop(f); out.start_file(name.as_str(), opts).map_err(ioerr)?; write(&mut zip, &name, value, &mut out)?; }
        else { out.raw_copy_file(f).map_err(ioerr)?; }
    }
    if !parts.is_empty() { return Err(INVALID.into()); }
    out.finish().map_err(ioerr)?.into_inner().map_err(ioerr)
}
