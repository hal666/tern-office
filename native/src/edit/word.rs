//! Main-story WordprocessingML edits: byte-offset selectors + minimal XML patching.

use super::{apply, check_revision, check_revision_zip, children, ioerr, open_end, package, prefix, text_diff, transaction, valid_chars, xml, Patch, Res, INVALID};
use roxmltree::Node;
use serde::Deserialize;
use std::{borrow::Cow, collections::{HashMap, HashSet}, fs::File, io::{Read, Seek, Write}, path::Path};

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const MAIN: &str = "word/document.xml";
const DOC: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml";
const SETTINGS: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml";
const SPECIAL: &str = "只能编辑正文、标题和表格中的普通文本段落；域、书签、绘图、控件等特殊内容仅支持预览";
const PROTECTED: &str = "文档受保护、标记为只读或含修订，请在 WPS 或 Word 中处理后重试";
const BIG: &str = "修改后的文档超过轻编辑的安全上限，请分批处理或使用 WPS 或 Word";

#[derive(Deserialize)] #[serde(deny_unknown_fields)] pub(crate) struct Inspect { pub(super) revision: String, pub(super) paragraph: usize }
#[derive(Deserialize)] #[serde(deny_unknown_fields)] pub(crate) struct Save { pub(super) revision: String, pub(super) destination: Option<String>, pub(super) changes: Vec<Change> }
#[derive(Deserialize)] #[serde(deny_unknown_fields)] pub(super) struct Change { pub(super) paragraph: usize, pub(super) text: String }

fn w(n: Node, name: &str) -> bool { n.has_tag_name((W, name)) }
fn attr<'a>(n: Node<'a, '_>, key: &str) -> Option<&'a str> { n.attribute((W, key)) }

fn utf8(s: &str) -> Res<&str> {
    let s = s.strip_prefix('\u{feff}').unwrap_or(s);
    if let Some(decl) = s.strip_prefix("<?xml").filter(|v| v.starts_with(char::is_whitespace)).and_then(|v| v.split_once("?>")).map(|v| v.0) {
        if let Some((_, enc)) = decl.split_once("encoding") {
            let value = enc.trim_start().strip_prefix('=').map(str::trim_start).ok_or(INVALID)?;
            let q = value.chars().next().filter(|c| matches!(c, '\'' | '"')).ok_or(INVALID)?;
            if !value[1..].split(q).next().is_some_and(|v| v.eq_ignore_ascii_case("UTF-8")) { return Err("仅支持 UTF-8 编码的普通 .docx 文档".into()); }
        }
    }
    Ok(s)
}

fn load_zip<R: Read + Seek>(zip: &mut zip::ZipArchive<R>) -> Res<String> {
    package::inspect_zip(zip, "docx", |zip, dir| {
        if dir.main != MAIN || dir.content(MAIN) != Some(DOC) { return Err("文件内容不是标准正文路径的普通 .docx 文档，修改扩展名不会转换格式".into()); }
        for (rels, role, conv, mime) in [
            (&dir.rels, "settings", "word/settings.xml", SETTINGS),
            (&dir.root, "extended-properties", "docProps/app.xml", "application/vnd.openxmlformats-officedocument.extended-properties+xml"),
            (&dir.root, "custom-properties", "docProps/custom.xml", "application/vnd.openxmlformats-officedocument.custom-properties+xml"),
        ] {
            let name = package::unique(rels, role)?;
            if zip.index_for_name(conv).is_some() && name.as_deref() != Some(conv) { return Err(INVALID.into()); }
            let Some(part) = name else { continue };
            if dir.content(&part) != Some(mime) { return Err(INVALID.into()); }
            let s = package::read_part(zip, &part, package::CONTROL_LIMIT)?; let d = xml(utf8(&s)?)?; let root = d.root_element();
            if role == "settings" && !w(root, "settings") { return Err(INVALID.into()); }
            for n in root.descendants().filter(Node::is_element) {
                if (w(n, "documentProtection") && !matches!(attr(n, "enforcement"), Some("0"|"false"|"off")))
                    || w(n, "writeProtection") || w(n, "trackRevisions") && !matches!(attr(n, "val"), Some("0"|"false"|"off"))
                    || role == "extended-properties" && n.tag_name().name() == "DocSecurity" && n.text().and_then(|v| v.trim().parse::<u32>().ok()) != Some(0)
                    || role == "custom-properties" && n.attribute("name").is_some_and(|a| a.eq_ignore_ascii_case("_MarkAsFinal")) && !children(n).all(|v| matches!(v.text().map(str::trim), Some("0"|"false"))) {
                    return Err(PROTECTED.into());
                }
            }
        }
        package::read_part(zip, MAIN, package::XML_LIMIT)
    })
}
fn load(file: &File) -> Res<(package::Zip<'_>, String)> {
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file)).map_err(|e| format!("不是可编辑的未加密 .docx 文件：{e}"))?;
    let s = load_zip(&mut zip)?; Ok((zip, s))
}

pub(crate) fn blocked_paragraphs(root: Node) -> Res<HashSet<usize>> {
    if !w(root, "document") || children(root).filter(|n| w(*n, "body")).count() != 1 { return Err(INVALID.into()); }
    let (mut blocked, mut ranges, mut fields, mut hidden_until) = (HashSet::new(), HashSet::new(), 0usize, 0usize);
    for n in root.descendants().filter(Node::is_element) {
        let name = n.tag_name().name();
        if n.tag_name().namespace() != Some(W) {
            if matches!(name, "conflictIns"|"conflictDel") || name.starts_with("customXmlConflict") && name.contains("Range") { return Err(PROTECTED.into()); }
            continue;
        }
        if matches!(name, "fldChar"|"bookmarkStart"|"bookmarkEnd"|"commentRangeStart"|"commentRangeEnd"|"permStart"|"permEnd")
            && n.ancestors().any(|a| a.has_tag_name(("http://schemas.openxmlformats.org/markup-compatibility/2006", "AlternateContent"))) { return Err(SPECIAL.into()); }
        match name {
            "p" if fields != 0 || !ranges.is_empty() || n.range().start < hidden_until => { blocked.insert(n.range().start); }
            "vMerge" | "hMerge" if attr(n, "val") != Some("restart") => if let Some(tc) = n.parent_element().filter(|v| w(*v, "tcPr")).and_then(|v| v.parent_element()).filter(|v| w(*v, "tc")) { hidden_until = hidden_until.max(tc.range().end); },
            "hidden" if !matches!(attr(n, "val"), Some("0"|"false"|"off")) => if let Some(tr) = n.parent_element().filter(|v| w(*v, "trPr")).and_then(|v| v.parent_element()).filter(|v| w(*v, "tr")) { hidden_until = hidden_until.max(tr.range().end); },
            "ins"|"del"|"delText"|"delInstrText"|"cellIns"|"cellDel"|"cellMerge"|"numberingChange"|"documentProtection"|"writeProtection" => return Err(PROTECTED.into()),
            name if name.starts_with("moveFrom") || name.starts_with("moveTo") || name.ends_with("PrChange") || name.ends_with("GridChange") || name.starts_with("customXml") && name.contains("Range") => return Err(PROTECTED.into()),
            "fldChar" => match attr(n, "fldCharType") { Some("begin") => fields += 1, Some("separate") if fields > 0 => (), Some("end") if fields > 0 => fields -= 1, _ => return Err(SPECIAL.into()) },
            "bookmarkStart"|"commentRangeStart"|"permStart" => if !ranges.insert((name.strip_suffix("Start").unwrap(), attr(n, "id").ok_or(INVALID)?)) { return Err(SPECIAL.into()); },
            "bookmarkEnd"|"commentRangeEnd"|"permEnd" => if !ranges.remove(&(name.strip_suffix("End").unwrap(), attr(n, "id").ok_or(INVALID)?)) { return Err(SPECIAL.into()); },
            _ => (),
        }
    }
    if fields != 0 || !ranges.is_empty() { Err(SPECIAL.into()) } else { Ok(blocked) }
}

fn layout_only(n: Node) -> bool { n.children().all(|c| c.is_element() || c.is_text() && c.text().unwrap_or("").trim().is_empty()) }
fn properties(n: Node) -> bool {
    n.descendants().filter(Node::is_element).all(|c| c.tag_name().namespace() == Some(W) && matches!(c.tag_name().name(),
        "pPr"|"rPr"|"pStyle"|"keepNext"|"keepLines"|"pageBreakBefore"|"framePr"|"widowControl"|"numPr"|"ilvl"|"numId"|"suppressLineNumbers"|"pBdr"|"top"|"left"|"bottom"|"right"|"between"|"bar"|"shd"|"tabs"|"tab"|"suppressAutoHyphens"|"kinsoku"|"wordWrap"|"overflowPunct"|"topLinePunct"|"autoSpaceDE"|"autoSpaceDN"|"bidi"|"adjustRightInd"|"snapToGrid"|"spacing"|"ind"|"contextualSpacing"|"mirrorIndents"|"suppressOverlap"|"jc"|"textDirection"|"textAlignment"|"textboxTightWrap"|"outlineLvl"|"divId"|"cnfStyle"|"rStyle"|"rFonts"|"b"|"bCs"|"i"|"iCs"|"caps"|"smallCaps"|"strike"|"dstrike"|"outline"|"shadow"|"emboss"|"imprint"|"noProof"|"color"|"w"|"kern"|"position"|"sz"|"szCs"|"highlight"|"u"|"effect"|"bdr"|"fitText"|"vertAlign"|"rtl"|"cs"|"em"|"lang"|"eastAsianLayout"))
}
fn plain_run(r: Node) -> bool {
    w(r, "r") && layout_only(r) && children(r).all(|c| if w(c, "rPr") { properties(c) } else if w(c, "t") {
        c.children().all(|v| v.is_text()) && c.children().count() <= 1 && c.attributes().all(|a| a.namespace() == Some("http://www.w3.org/XML/1998/namespace") && a.name() == "space")
    } else {
        c.first_child().is_none() && ((w(c, "tab") || w(c, "cr")) && c.attributes().len() == 0 || w(c, "br") && c.attributes().all(|a| a.namespace() == Some(W) && a.name() == "type" && a.value() == "textWrapping"))
    })
}
fn plain_paragraph(p: Node) -> bool {
    let mut parts = children(p);
    while let Some(n) = parts.next() {
        if w(n, "bookmarkStart") {
            let Some(end) = parts.next() else { return false };
            if !w(end, "bookmarkEnd") || attr(n, "id").is_none() || attr(end, "id") != attr(n, "id") || n.first_child().is_some() || end.first_child().is_some()
                || !n.attributes().all(|a| a.namespace() == Some(W) && matches!(a.name(), "id" | "name")) || !end.attributes().all(|a| a.namespace() == Some(W) && a.name() == "id") { return false; }
        } else if !(if w(n, "pPr") { properties(n) } else { plain_run(n) }) { return false; }
    }
    true
}
pub(crate) fn editable_paragraph(p: Node) -> bool {
    if !w(p, "p") { return false; }
    let mut a = p.parent_element();
    while let Some(tc) = a.filter(|n| w(*n, "tc")) { a = tc.parent_element().filter(|n| w(*n, "tr")).and_then(|n| n.parent_element()).filter(|n| w(*n, "tbl")).and_then(|n| n.parent_element()); }
    a.filter(|n| w(*n, "body")).and_then(|n| n.parent_element()).is_some_and(|n| w(n, "document") && n == p.document().root_element()) && layout_only(p) && plain_paragraph(p)
}
fn slots<'a, 'i>(p: Node<'a, 'i>) -> impl Iterator<Item = Node<'a, 'i>> { children(p).filter(|n| w(*n, "r")).flat_map(children).filter(|n| !w(*n, "rPr")) }
fn token<'a>(n: Node<'a, '_>) -> &'a str { if w(n, "t") { n.text().unwrap_or("") } else if w(n, "tab") { "\t" } else { "\n" } }
fn allowed(p: Node, blocked: &HashSet<usize>) -> bool { !blocked.contains(&p.range().start) && editable_paragraph(p) }

pub(crate) fn preview_body(path: &Path) -> Res<String> { Ok(load(&transaction::source(path, "docx")?)?.1) }
pub(crate) fn preview_body_pkg(path: &Path, pkg: &mut crate::pkg::Package) -> Res<String> { let _s = transaction::source(path, "docx")?; load_zip(pkg.zip_mut()) }
fn parse_body(s: &str) -> Res<(roxmltree::Document<'_>, HashSet<usize>)> { let d = xml(s)?; let blocked = blocked_paragraphs(d.root_element())?; Ok((d, blocked)) }
pub(crate) fn editable_body(raw: &str) -> Res<(roxmltree::Document<'_>, HashSet<usize>)> {
    let (d, blocked) = parse_body(utf8(raw)?)?;
    if !d.descendants().any(|p| w(p, "p") && allowed(p, &blocked)) { return Err(SPECIAL.into()); }
    Ok((d, blocked))
}
pub(crate) fn inspect(path: &Path, request: Inspect) -> Res<String> {
    if super::legacy::ext(path) == Some("doc") { return super::legacy::inspect_word(path, request); }
    let source = transaction::source(path, "docx")?; let (zip, s) = load(&source)?;
    check_revision_zip(path, &zip, &request.revision)?;
    let (d, blocked) = parse_body(utf8(&s)?)?;
    let p = d.descendants().find(|n| w(*n, "p") && n.range().start == request.paragraph).filter(|p| allowed(*p, &blocked)).ok_or(SPECIAL)?;
    let text = slots(p).map(token).collect();
    check_revision_zip(path, &zip, &request.revision)?; Ok(text)
}

fn normalize(s: &str) -> Res<Cow<'_, str>> {
    if !valid_chars(s) { return Err("段落含不支持的控制字符".into()); }
    if !s.contains('\r') { return Ok(Cow::Borrowed(s)); }
    let (mut out, mut chars) = (String::with_capacity(s.len()), s.chars().peekable());
    while let Some(c) = chars.next() { if c == '\r' { if chars.peek() == Some(&'\n') { chars.next(); } out.push('\n'); } else { out.push(c); } }
    Ok(Cow::Owned(out))
}
fn emit(out: &mut String, pieces: &[&str]) -> Res<()> {
    if (out.len() + pieces.iter().map(|s| s.len()).sum::<usize>()) as u64 > package::XML_LIMIT { return Err(BIG.into()); }
    for &s in pieces { out.push_str(s); } Ok(())
}
fn fragment(out: &mut String, text: &str, ns: &str) -> Res<()> {
    let mut rest = text;
    while !rest.is_empty() {
        let i = rest.find(['\t', '\n']).unwrap_or(rest.len());
        if i != 0 {
            emit(out, &["<", ns, "t xml:space=\"preserve\">"])?; let mut s = &rest[..i];
            while let Some(j) = s.find(['<', '>', '&', '\r']) {
                emit(out, &[&s[..j], match s.as_bytes()[j] { b'<' => "&lt;", b'>' => "&gt;", b'&' => "&amp;", _ => "&#13;" }])?; s = &s[j + 1..];
            }
            emit(out, &[s, "</", ns, "t>"])?;
        }
        if i == rest.len() { break; }
        emit(out, &["<", ns, if rest.as_bytes()[i] == b'\t' { "tab" } else { "br" }, "/>"])?; rest = &rest[i + 1..];
    }
    Ok(())
}
fn append(s: &str, n: Node, mut content: String) -> Patch {
    let (r, end) = (n.range(), open_end(s, n));
    if s.as_bytes()[end - 1] == b'/' { content.insert(0, '>'); content.push_str(&format!("</{}{}>", prefix(s, n), n.tag_name().name())); (end - 1..end + 1, content) }
    else { let pos = r.start + s[r].rfind("</").unwrap(); (pos..pos, content) }
}
fn edit(s: &str, p: Node, text: &str, patches: &mut Vec<Patch>) -> Res<()> {
    let old: String = slots(p).map(token).collect(); if text == old { return Ok(()); }
    if old.is_empty() {
        let r = children(p).find(|n| w(*n, "r")); let n = r.unwrap_or(p); let ns = prefix(s, n);
        let mut add = if r.is_some() { String::new() } else { format!("<{ns}r>") }; fragment(&mut add, text, ns)?;
        if r.is_none() { add.push_str(&format!("</{ns}r>")); }
        patches.push(append(s, n, add)); return Ok(());
    }
    let ((start, end, mid), mut pos, mut inserted) = (text_diff(&old, text), 0, false);
    for n in slots(p) {
        let (v, lo) = (token(n), pos); pos += v.len(); if v.is_empty() { continue; }
        let replace = lo < end && pos > start; let anchor = !inserted && (replace || start == end && lo <= start && start <= pos);
        if !replace && !anchor { continue; }
        let (ns, mut value) = (prefix(s, n.parent_element().unwrap()), String::new());
        fragment(&mut value, &v[..start.saturating_sub(lo).min(v.len())], ns)?;
        if anchor { fragment(&mut value, mid, ns)?; inserted = true; }
        fragment(&mut value, &v[end.saturating_sub(lo).min(v.len())..], ns)?;
        patches.push((n.range(), value));
    }
    Ok(())
}

pub(crate) fn save(path: &Path, request: Save) -> Res<()> {
    if super::legacy::ext(path) == Some("doc") { return super::legacy::save_word(path, request); }
    let dest = request.destination.as_deref().map(Path::new);
    if let Some(d) = dest { transaction::name(d, "docx")?; }
    if request.changes.len() > 4096 || request.changes.is_empty() && dest.is_none() { return Err("覆盖保存需要至少一项修改，每次最多可保存 4096 个段落".into()); }
    let (mut inputs, mut bytes) = (HashMap::with_capacity(request.changes.len()), 0usize);
    for c in &request.changes {
        bytes = bytes.saturating_add(c.text.len()); if bytes > 8 * 1024 * 1024 { return Err("本次修改超过 8 MiB，请分批保存".into()); }
        if inputs.insert(c.paragraph, normalize(&c.text)?).is_some() { return Err("同一段落不能重复提交，请重新打开预览".into()); }
    }
    let _lock = dest.is_none().then(|| transaction::lock(path, "docx")).transpose()?;
    let source = transaction::source(path, "docx")?;
    if dest.is_none() && source.metadata().map_err(ioerr)?.permissions().readonly() { return Err("源文件为只读，请选择另存为".into()); }
    let (zip, raw) = load(&source)?; check_revision_zip(path, &zip, &request.revision)?;
    let s = utf8(&raw)?; let (d, blocked) = parse_body(s)?;
    let (mut patches, mut any, mut added) = (Vec::new(), false, 0usize);
    for p in d.descendants().filter(|n| w(*n, "p")) {
        if let Some(text) = inputs.remove(&p.range().start) {
            if !allowed(p, &blocked) { return Err(SPECIAL.into()); }
            let first = patches.len(); edit(s, p, &text, &mut patches)?;
            added += patches[first..].iter().map(|(_, v)| v.len()).sum::<usize>();
            if added as u64 > package::XML_LIMIT { return Err(BIG.into()); }
            any = true;
        } else if !any && inputs.is_empty() { any = allowed(p, &blocked); }
        if any && inputs.is_empty() { break; }
    }
    if !inputs.is_empty() || !any { return Err(SPECIAL.into()); }
    drop(d);
    let mut parts = HashMap::new();
    if !patches.is_empty() {
        let size = raw.len() - patches.iter().map(|(r, _)| r.len()).sum::<usize>() + added;
        if size as u64 > package::XML_LIMIT { return Err(BIG.into()); }
        let mut result = Vec::with_capacity(size); result.extend_from_slice(&raw.as_bytes()[..raw.len() - s.len()]);
        apply(&mut result, s, &mut patches)?; let result = String::from_utf8(result).map_err(ioerr)?;
        xml(utf8(&result)?)?; parts.insert(MAIN.to_owned(), result);
    } else if dest.is_none() { return check_revision_zip(path, &zip, &request.revision); }
    drop(raw); drop(patches);
    let target = dest.unwrap_or(path); let (temp, file) = transaction::temp(target)?;
    let file = package::write_zip(zip, file, parts, |_, _, s, out| out.write_all(s.as_bytes()).map_err(ioerr))?;
    file.sync_all().map_err(ioerr)?; drop(file);
    transaction::publish(temp, target, dest.is_none(), source, || check_revision(path, &request.revision))
}
