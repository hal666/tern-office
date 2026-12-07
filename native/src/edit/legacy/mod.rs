//! Legacy .doc/.xls safe preview, inspect, byte-preserving patch, and OOXML modernization.

mod biff;
mod opc;
mod sst;
mod word;
use super::{check_revision, ioerr, text_diff, transaction, valid_chars, xml_escape, Res};
use serde_json::{json, Value};
use std::{collections::{BTreeMap, HashMap}, fs::File, path::Path};

const BIG: &str = "旧版文件内容超过安全解析上限";
const INVALID: &str = "旧版 Office 文件结构无效或暂不支持";
const WORD_COPY: &str = "另存为 .docx 仅导出正文文本和简单 HTML 表格，不保留原版式、对象、修订或外部引用。原件不变。";
const SHEET_COPY: &str = "另存为 .xlsx 仅导出工作表的已保存值及合并区域，不复制公式、原始样式、对象或外部引用。";

fn u16at(b: &[u8], o: usize) -> Res<u16> { Ok(u16::from_le_bytes(b.get(o..o + 2).ok_or(INVALID)?.try_into().unwrap())) }
fn u32at(b: &[u8], o: usize) -> Res<u32> { Ok(u32::from_le_bytes(b.get(o..o + 4).ok_or(INVALID)?.try_into().unwrap())) }

pub(crate) fn ext(path: &Path) -> Option<&'static str> {
    ["doc", "xls"].into_iter().find(|e| path.extension().is_some_and(|s| s.eq_ignore_ascii_case(e)))
}
pub(crate) fn locked(path: &Path, ext: &str) -> Res<File> { let f = transaction::source(path, ext)?; limit(&f)?; Ok(f) }
fn len_ok(count: usize, bytes: usize, copy: bool) -> Res<()> {
    if count == 0 && !copy || count > 4096 || bytes > 8 * 1024 * 1024 { Err("覆盖保存需要至少一项修改，每次最多 4096 项、8 MiB".into()) } else { Ok(()) }
}
fn limit(file: &File) -> Res<()> { if file.metadata().map_err(ioerr)?.len() > 128 * 1024 * 1024 { Err(BIG.into()) } else { Ok(()) } }

pub(crate) fn render(path: &Path, f: &File, ext: &str, revision: &str, out: &mut crate::out::Out) -> Res<Value> {
    let (mut meta, copy, note, modern) = if ext == "doc" {
        let doc = word::load(f)?;
        (doc.render(out)?, !doc.in_place(), WORD_COPY, "docx")
    } else {
        let mut formulas = Vec::<Vec<(u16, u16)>>::new();
        let writable = biff::scan_with(f, |i, r, c| {
            if formulas.len() <= i { formulas.resize_with(i + 1, Vec::new); }
            formulas[i].push((r, c));
        })?.writable;
        (crate::xlsx::render_xls(path, out, &formulas)?, !writable, SHEET_COPY, "xlsx")
    };
    meta["revision"] = json!(revision); meta["saveAsOnly"] = json!(copy); meta["saveAsExtension"] = json!(modern);
    if !meta["notes"].is_array() { meta["notes"] = json!([]); }
    meta["notes"].as_array_mut().unwrap().push(json!(note));
    Ok(meta)
}

fn publish(path: &Path, ext: &str, modern: &str, dest: Option<&Path>, token: Option<&str>, write: impl FnOnce(&File, &mut File, bool) -> Res<()>) -> Res<()> {
    if let Some(d) = dest { transaction::name(d, modern)?; if d.exists() { return Err("目标文件已存在，请选择新的文件名".into()); } }
    let _lock = dest.is_none().then(|| transaction::lock(path, ext)).transpose()?;
    let source = locked(path, ext)?;
    if let Some(rev) = token { check_revision(path, rev)?; }
    if dest.is_none() && source.metadata().map_err(ioerr)?.permissions().readonly() { return Err("源文件为只读，请另存为".into()); }
    let target = dest.unwrap_or(path);
    let (temp, mut f) = transaction::temp(target)?;
    write(&source, &mut f, dest.is_some())?;
    f.sync_all().map_err(ioerr)?; drop(f);
    transaction::publish(temp, target, dest.is_none(), source, || token.map_or(Ok(()), |rev| check_revision(path, rev)))
}

pub(crate) fn modernize(path: &Path, dest: &Path) -> Res<()> {
    match ext(path) {
        Some("doc") => publish(path, "doc", "docx", Some(dest), None, |f, out, _| opc::word(out, &word::load(f)?, &HashMap::new())),
        Some("xls") => publish(path, "xls", "xlsx", Some(dest), None, |f, out, _| { biff::scan(f)?; opc::book(path, out, &mut BTreeMap::new()) }),
        _ => Err("modernize 只接受 .doc 或 .xls 源文件".into()),
    }
}
pub(super) fn inspect_word(path: &Path, r: super::word::Inspect) -> Res<String> {
    let f = locked(path, "doc")?; check_revision(path, &r.revision)?; word::inspect(&f, r.paragraph)
}
pub(super) fn save_word(path: &Path, r: super::word::Save) -> Res<()> {
    len_ok(r.changes.len(), r.changes.iter().map(|c| c.text.len()).sum(), r.destination.is_some())?;
    let mut changes = HashMap::new();
    for c in &r.changes {
        if !valid_chars(&c.text) || changes.insert(c.paragraph, c.text.as_str()).is_some() { return Err("段落修改重复或含不支持的控制字符".into()); }
    }
    publish(path, "doc", "docx", r.destination.as_deref().map(Path::new), Some(&r.revision), |f, out, copy| {
        let doc = word::load(f)?;
        if changes.keys().any(|i| *i >= doc.paras.len()) { return Err(INVALID.into()); }
        if copy { opc::word(out, &doc, &changes) } else { doc.patch(out, &changes) }
    })
}
type Edits<'a> = BTreeMap<&'a str, BTreeMap<(u32, u32), &'a str>>;
pub(super) fn inspect_sheet(path: &Path, r: super::Inspect) -> Res<String> {
    let f = locked(path, "xls")?; check_revision(path, &r.revision)?; biff::scan(&f)?;
    opc::inspect(&mut opc::open_book(path)?, &r.sheet, super::coord(r.row, r.col)?)
}
pub(super) fn save_sheet(path: &Path, r: super::Save) -> Res<()> {
    len_ok(r.changes.len(), r.changes.iter().map(|c| c.text.len()).sum(), r.destination.is_some())?;
    let mut changes = Edits::new();
    for c in &r.changes {
        super::sheet::valid_text(&c.text)?;
        if c.text.starts_with('=') || changes.entry(&c.sheet).or_default().insert(super::coord(c.row, c.col)?, &c.text).is_some() {
            return Err("不能输入公式或重复提交单元格".into());
        }
    }
    publish(path, "xls", "xlsx", r.destination.as_deref().map(Path::new), Some(&r.revision), |f, out, copy| {
        let info = biff::scan(f)?;
        if copy { opc::book(path, out, &mut changes) } else {
            let mut book = opc::open_book(path)?;
            for (s, vals) in &changes { opc::check_cells(&mut book, s, vals)?; }
            info.patch(f, out, changes)
        }
    })
}
