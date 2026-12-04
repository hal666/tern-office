//! Light OOXML editing. The native boundary validates the snapshot and every edit
//! independently of preview JSON. Unchanged ZIP members never pass through an XML serializer.
pub(crate) mod advanced;
pub(crate) mod legacy;
mod package;
mod sheet;
mod transaction;
pub(crate) mod word;
#[cfg(test)]
mod tests;

use roxmltree::{Document, Node, ParsingOptions};
use serde::Deserialize;
use std::{collections::{BTreeMap, HashMap}, io::Write, ops::Range, path::Path};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Inspect { pub revision: String, pub sheet: String, pub row: u32, pub col: u32 }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Save { pub revision: String, pub destination: Option<String>, pub changes: Vec<Change> }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Change { pub sheet: String, pub row: u32, pub col: u32, pub text: String }

type Res<T> = Result<T, String>;
type Coord = (u32, u32);
type Inputs<'a> = BTreeMap<Coord, Option<&'a str>>;
type Patch = (Range<usize>, String);

const X: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const INVALID: &str = "Office 文件结构不受支持或不完整，请使用 WPS 或 Office 另存为普通文档后重试";
fn xml(s: &str) -> Res<Document<'_>> {
    Document::parse_with_options(s, ParsingOptions { allow_dtd: false, nodes_limit: 1_000_000 })
        .map_err(|e| format!("无法安全解析 Office XML：{e}"))
}
fn children<'a,'i>(n: Node<'a,'i>) -> impl Iterator<Item=Node<'a,'i>> { n.children().filter(Node::is_element) }
fn is(n: Node, name: &str) -> bool { n.has_tag_name((X, name)) }
fn only<'a,'i>(n: Node<'a,'i>, name: &str) -> Res<Node<'a,'i>> {
    let mut it = children(n).filter(|n| is(*n, name));
    let one = it.next().ok_or(INVALID)?;
    if it.next().is_some() { return Err(INVALID.into()); }
    Ok(one)
}
// Qualified names are taken from the original start tag, not guessed from a namespace map:
// the element itself may introduce/rebind its prefix.
fn prefix<'a>(s: &'a str, n: Node) -> &'a str {
    let tag = s[n.range().start+1..].split([' ', '\t', '\r', '\n', '/', '>']).next().unwrap_or("");
    tag.find(':').map_or("", |i| &tag[..=i])
}
fn open_end(s: &str, n: Node) -> usize {
    let start = n.range().start;
    let mut quote = 0;
    for (i,&b) in s.as_bytes()[start..n.range().end].iter().enumerate() {
        match b { b'\''|b'"' if quote == 0 => quote = b, b if b == quote => quote = 0,
            b'>' if quote == 0 => return start+i, _ => () }
    }
    unreachable!("parsed XML start tag")
}
fn insertion(s: &str, n: Node) -> usize {
    let i = open_end(s,n);
    if s.as_bytes()[i-1] == b'/' { i-1 } else { i }
}
fn apply<W: Write>(w: &mut W, s: &str, patches: &mut [Patch]) -> Res<()> {
    // Stable sort: several absent cells may be inserted at the same gap, in column order.
    patches.sort_by_key(|(r,_)| (r.start,r.end));
    let mut last = 0;
    for (r,v) in patches {
        w.write_all(s.get(last..r.start).ok_or(INVALID)?.as_bytes()).map_err(ioerr)?;
        w.write_all(v.as_bytes()).map_err(ioerr)?;
        last = r.end;
    }
    w.write_all(s.get(last..).ok_or(INVALID)?.as_bytes()).map_err(ioerr)
}
fn ioerr(e: impl std::fmt::Display) -> String { format!("读写文件失败：{e}") }
fn check_revision(path: &Path, expected: &str) -> Res<()> {
    if expected.is_empty() || crate::revision(path)? != expected {
        return Err("源文件已更改，请重新打开预览后再编辑".into());
    }
    Ok(())
}
fn coord(row: u32, col: u32) -> Res<Coord> {
    if !(1..=1_048_576).contains(&row) || !(1..=16_384).contains(&col) { Err("单元格坐标超出 Excel 范围".into()) }
    else { Ok((row,col)) }
}

pub(crate) fn eligible(path: &Path) -> Res<()> {
    let source = transaction::source(path, "xlsx")?;
    package::Book::open(&source)?.editable_sheet()
}

pub(crate) fn inspect(path: &Path, request: Inspect) -> Res<String> {
    if legacy::ext(path)==Some("xls") { return legacy::inspect_sheet(path, request); }
    let source = transaction::source(path, "xlsx")?;
    check_revision(path, &request.revision)?;
    let mut book = package::Book::open(&source)?;
    let mut inputs = Inputs::new();
    inputs.insert(coord(request.row,request.col)?, None);
    let (_, plan) = book.sheet(&request.sheet, &inputs)?;
    check_revision(path,&request.revision)?;
    plan.inspected.ok_or_else(|| INVALID.into())
}

pub(crate) fn save(path: &Path, request: Save) -> Res<()> {
    if legacy::ext(path)==Some("xls") { return legacy::save_sheet(path, request); }
    let dest = request.destination.as_deref().map(Path::new);
    if let Some(d) = dest { transaction::name(d,"xlsx")?; }
    if (request.changes.is_empty() && dest.is_none()) || request.changes.len() > 4096 {
        return Err("覆盖保存需要至少一项修改，每次最多可保存 4096 个单元格".into());
    }
    let mut by_sheet: BTreeMap<&str, Inputs> = BTreeMap::new();
    let mut bytes = 0usize;
    for c in &request.changes {
        bytes = bytes.saturating_add(c.text.len());
        if bytes > 8*1024*1024 { return Err("本次修改超过 8 MiB，请分批保存".into()); }
        if c.text.starts_with('=') { return Err("轻编辑不支持以 = 开头的公式，请输入普通数值或文本".into()); }
        sheet::valid_text(&c.text)?;
        if by_sheet.entry(&c.sheet).or_default().insert(coord(c.row,c.col)?, Some(&c.text)).is_some() {
            return Err("同一单元格不能重复提交，请重新打开预览".into());
        }
    }
    // Keep source and transaction guards alive through publication, including final revision read.
    let _lock = if dest.is_none() { Some(transaction::lock(path,"xlsx")?) } else { None };
    let source = transaction::source(path, "xlsx")?;
    check_revision(path, &request.revision)?;
    if dest.is_none() && source.metadata().map_err(ioerr)?.permissions().readonly() {
        return Err("源文件为只读，请选择另存为".into());
    }
    let mut book = package::Book::open(&source)?;
    let mut patches = HashMap::new();
    if by_sheet.is_empty() { book.editable_sheet()?; }
    let mut changed_shared = false;
    for (name, inputs) in by_sheet {
        let (part, plan) = book.sheet(name,&inputs)?;
        changed_shared |= plan.changed_shared;
        if !plan.patches.is_empty() { patches.insert(part,plan.patches); }
    }
    if patches.is_empty() && dest.is_none() { return check_revision(path,&request.revision); }
    if !patches.is_empty() {
        book.mark_recalc(&mut patches)?;
        if changed_shared { book.omit_sst_counts(&mut patches)?; }
    }
    let target = dest.unwrap_or(path);
    let (temp, file) = transaction::temp(target)?;
    let file = book.write(file,patches)?;
    if dest.is_none() { transaction::permissions(&source,&file)?; }
    file.sync_all().map_err(ioerr)?;
    drop(file);
    transaction::publish(temp, target, dest.is_none(), source, || check_revision(path, &request.revision))
}
