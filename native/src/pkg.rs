//! OPC (zip) package under .docx / .xlsx: lazy-init raw zip for fast cache hits, parts & rels.

use std::{collections::HashMap, fs::File, hash::{DefaultHasher, Hash, Hasher}, io::{BufRead, BufReader, Read}, path::Path};

const MAX_PART: u64 = 512 * 1024 * 1024;
const REL_OFFICE_DOC: &str = "/officeDocument";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind { Docx, Xlsx }

#[derive(Clone, Debug)]
pub struct Rel { pub kind: String, pub target: String, pub external: bool }
pub type Rels = HashMap<String, Rel>;

pub struct RawPackage { zip: zip::ZipArchive<BufReader<File>> }

pub struct Package {
    zip: zip::ZipArchive<BufReader<File>>,
    names: HashMap<String, usize>,
    main: String,
    kind: Kind,
}

pub(crate) fn revision_stamp_zip<R: Read + std::io::Seek>(stat: u64, zip: &zip::ZipArchive<R>) -> Result<u64, String> {
    let mut hash = DefaultHasher::new();
    stat.hash(&mut hash);
    let meta = zip.metadata();
    for i in 0..meta.len() {
        let entry = meta.entry(i).map_err(|e| format!("无法读取工作簿目录: {e}"))?;
        (entry.name_raw(), entry.crc32(), entry.size()).hash(&mut hash);
    }
    Ok(hash.finish())
}

impl RawPackage {
    pub fn open(path: &Path) -> Result<RawPackage, String> {
        let f = File::open(path).map_err(|e| format!("无法打开文件: {e}"))?;
        let mut reader = BufReader::new(f);
        let header = reader.fill_buf().map_err(|e| format!("无法读取文件: {e}"))?;
        if header.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]) {
            return Err("这不是未加密的 Office Open XML 文档。旧版 Excel 工作簿请以 .xls 打开；旧版 Word .doc 和加密文档不支持预览".into());
        }
        if !header.starts_with(b"PK\x03\x04") { return Err("不是 Office Open XML 文件（zip 包头缺失）".into()); }
        let zip = zip::ZipArchive::new(reader).map_err(|e| format!("zip 包损坏: {e}"))?;
        Ok(RawPackage { zip })
    }

    pub(crate) fn revision_stamp(&self, stat: u64) -> Result<u64, String> { revision_stamp_zip(stat, &self.zip) }

    pub fn init(self) -> Result<Package, String> {
        let zip = self.zip;
        let names = zip.file_names().enumerate()
            .filter_map(|(i, name)| Some((name.ok()?.trim_start_matches('/').to_ascii_lowercase(), i)))
            .collect();
        let mut pkg = Package { zip, names, main: String::new(), kind: Kind::Docx };
        let root = pkg.rels("")?;
        let main = root.values().find(|r| r.kind.ends_with(REL_OFFICE_DOC) && !r.external).map(|r| r.target.clone())
            .or_else(|| ["word/document.xml", "xl/workbook.xml"].iter().find(|p| pkg.has(p)).map(|p| (*p).into()))
            .ok_or("找不到主文档部件（不是 Word / Excel 文件？）")?;
        let lower = main.to_ascii_lowercase();
        pkg.kind = if lower.ends_with("workbook.xml") || lower.starts_with("xl/") { Kind::Xlsx }
            else if lower.starts_with("ppt/") { return Err("这是 PowerPoint 文件，暂不支持预览".into()); }
            else { Kind::Docx };
        pkg.main = main;
        Ok(pkg)
    }
}

impl Package {
    pub fn open(path: &Path) -> Result<Package, String> { RawPackage::open(path)?.init() }
    pub fn kind(&self) -> Kind { self.kind }
    pub fn main(&self) -> &str { &self.main }
    pub(crate) fn zip_mut(&mut self) -> &mut zip::ZipArchive<BufReader<File>> { &mut self.zip }
    pub fn has(&self, part: &str) -> bool { self.names.contains_key(&part.trim_start_matches('/').to_ascii_lowercase()) }

    pub fn bytes(&mut self, part: &str) -> Option<Vec<u8>> {
        let &index = self.names.get(&part.trim_start_matches('/').to_ascii_lowercase())?;
        let mut f = self.zip.by_index(index).ok()?;
        if f.size() > MAX_PART { return None; }
        let mut buf = Vec::with_capacity(f.size() as usize);
        f.read_to_end(&mut buf).ok()?;
        Some(buf)
    }

    pub fn text(&mut self, part: &str) -> Option<String> { Some(decode_text(self.bytes(part)?)) }

    pub fn rels(&mut self, part: &str) -> Result<Rels, String> {
        let (dir, file) = part.rfind('/').map_or(("", part), |i| (&part[..i], &part[i + 1..]));
        let rels_name = if dir.is_empty() { format!("_rels/{file}.rels") } else { format!("{dir}/_rels/{file}.rels") };
        let Some(text) = self.text(&rels_name) else { return Ok(Rels::new()) };
        let doc = roxmltree::Document::parse_with_options(&text, crate::xml::OPTS).map_err(|e| format!("{rels_name}: {e}"))?;
        let mut out = Rels::new();
        for r in doc.root_element().children().filter(|n| n.is_element()) {
            let (Some(id), Some(target)) = (r.attribute("Id"), r.attribute("Target")) else { continue };
            let external = r.attribute("TargetMode").is_some_and(|m| m.eq_ignore_ascii_case("External"));
            let target = if external { target.into() } else { resolve(dir, target) };
            out.insert(id.into(), Rel { kind: r.attribute("Type").unwrap_or("").into(), target, external });
        }
        Ok(out)
    }
}

pub fn resolve(dir: &str, target: &str) -> String {
    let target = target.split('#').next().unwrap_or("");
    let joined = if let Some(abs) = target.strip_prefix('/') { abs.into() } else if dir.is_empty() { target.into() } else { format!("{dir}/{target}") };
    let mut parts = Vec::new();
    for seg in joined.split('/') { match seg { "" | "." => {} ".." => { parts.pop(); } s => parts.push(s) } }
    percent_decode(&parts.join("/"))
}

fn percent_decode(s: &str) -> String {
    if !s.contains('%') { return s.into(); }
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = ((b[i + 1] as char).to_digit(16), (b[i + 2] as char).to_digit(16)) {
                out.push((h * 16 + l) as u8); i += 3; continue;
            }
        }
        out.push(b[i]); i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn decode_text(b: Vec<u8>) -> String {
    if b.starts_with(&[0xEF, 0xBB, 0xBF]) { return String::from_utf8_lossy(&b[3..]).into_owned(); }
    if b.len() >= 2 && (b[0] == 0xFF && b[1] == 0xFE || b[0] == 0xFE && b[1] == 0xFF) {
        let le = b[0] == 0xFF;
        let units: Vec<u16> = b[2..].chunks_exact(2).map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) }).collect();
        let s = String::from_utf16_lossy(&units);
        return if s.starts_with("<?xml") { s.find("?>").map_or(s.clone(), |e| s[e + 2..].into()) } else { s };
    }
    String::from_utf8(b).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resolves_relative_targets() {
        for (d, t, exp) in [("word", "media/image1.png", "word/media/image1.png"), ("xl/worksheets", "../drawings/drawing1.xml", "xl/drawings/drawing1.xml"),
            ("xl", "/xl/sharedStrings.xml", "xl/sharedStrings.xml"), ("", "word/document.xml", "word/document.xml"), ("word", "media/a%20b.png", "word/media/a b.png")] {
            assert_eq!(resolve(d, t), exp);
        }
    }
}
