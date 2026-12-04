//! Main-story WordprocessingML edits. Selectors are byte offsets into the same BOM-less
//! UTF-8 view used by the renderer. The package revision binds those offsets to one file.
use super::{apply, check_revision, children, ioerr, open_end, package, prefix, transaction, xml, Patch, Res, INVALID};
use roxmltree::Node;
use serde::Deserialize;
use std::{borrow::Cow, collections::{HashMap,HashSet}, fs::File, io::Write, path::Path};

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const MAIN: &str = "word/document.xml";
const DOC: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml";
const SETTINGS: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml";
const SPECIAL: &str = "只能编辑正文、标题和表格中的普通文本段落；域、书签、绘图、控件等特殊内容仅支持预览";
const PROTECTED: &str = "文档受保护、标记为只读或含修订，请在 WPS 或 Word 中处理后重试";
const BIG: &str = "修改后的文档超过轻编辑的安全上限，请分批处理或使用 WPS 或 Word";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Inspect { pub(super) revision: String, pub(super) paragraph: usize }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Save { pub(super) revision: String, pub(super) destination: Option<String>, pub(super) changes: Vec<Change> }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Change { pub(super) paragraph: usize, pub(super) text: String }

fn w(n: Node, name: &str) -> bool { n.has_tag_name((W,name)) }
fn attr<'a>(n: Node<'a,'_>, key: &str) -> Option<&'a str> { n.attribute((W,key)) }

fn utf8(s: &str) -> Res<&str> {
    let s = s.strip_prefix('\u{feff}').unwrap_or(s);
    // ZIP parts are UTF-8 decoded without transcoding. Never add UTF-8 characters to
    // XML which an Office consumer would interpret using a different declaration.
    if let Some(decl) = s.strip_prefix("<?xml").filter(|v|v.starts_with(char::is_whitespace)).and_then(|v|v.split_once("?>")).map(|v|v.0) {
        if let Some((_,enc)) = decl.split_once("encoding") {
            let value = enc.trim_start().strip_prefix('=').map(str::trim_start).ok_or(INVALID)?;
            let quote = value.chars().next().filter(|c|matches!(c,'\''|'"')).ok_or(INVALID)?;
            if !value[1..].split(quote).next().is_some_and(|v|v.eq_ignore_ascii_case("UTF-8")) {
                return Err("仅支持 UTF-8 编码的普通 .docx 文档".into());
            }
        }
    }
    Ok(s)
}

fn load(file: &File) -> Res<(package::Zip<'_>,String)> {
    package::open(file,"docx",|mut zip,dir| {
        if dir.main!=MAIN || dir.content(MAIN)!=Some(DOC) { return Err("文件内容不是标准正文路径的普通 .docx 文档，修改扩展名不会转换格式".into()); }
        // Follow OPC relationships, not assumed settings or metadata filenames. Fail
        // closed if a conventional control part exists but is not the declared one.
        for (rels, role, conventional, mime) in [
            (&dir.rels,"settings","word/settings.xml",SETTINGS),
            (&dir.root,"extended-properties","docProps/app.xml","application/vnd.openxmlformats-officedocument.extended-properties+xml"),
            (&dir.root,"custom-properties","docProps/custom.xml","application/vnd.openxmlformats-officedocument.custom-properties+xml"),
        ] {
            let name = package::unique(rels,role)?;
            if zip.index_for_name(conventional).is_some() && name.as_deref()!=Some(conventional) { return Err(INVALID.into()); }
            let Some(part) = name else { continue; };
            if dir.content(&part)!=Some(mime) { return Err(INVALID.into()); }
            let s = package::read_part(&mut zip,&part,package::CONTROL_LIMIT)?;
            let d = xml(utf8(&s)?)?;
            let root = d.root_element();
            if role=="settings" && !w(root,"settings") { return Err(INVALID.into()); }
            for n in root.descendants().filter(Node::is_element) {
                // WPS writes <w:documentProtection w:enforcement="0"/> even in new, unrestricted documents.
                if (w(n,"documentProtection") && !matches!(attr(n,"enforcement"), Some("0" | "false" | "off")))
                    || w(n,"writeProtection") || w(n,"trackRevisions") && !matches!(attr(n,"val"),Some("0"|"false"|"off"))
                    || role=="extended-properties" && n.tag_name().name()=="DocSecurity" && n.text().and_then(|v|v.trim().parse::<u32>().ok())!=Some(0)
                    || role=="custom-properties" && n.attribute("name").is_some_and(|a|a.eq_ignore_ascii_case("_MarkAsFinal")) && !children(n).all(|v|matches!(v.text().map(str::trim),Some("0"|"false"))) {
                    return Err(PROTECTED.into());
                }
            }
        }
        let s = package::read_part(&mut zip,MAIN,package::XML_LIMIT)?;
        Ok((zip,s))
    })
}

/// One forward pass for ranges whose endpoints can be outside the targeted paragraph.
/// Endpoint paragraphs also have non-plain markup and fail the local eligibility check.
pub(crate) fn blocked_paragraphs(root: Node) -> Res<HashSet<usize>> {
    if !w(root,"document") || children(root).filter(|n|w(*n,"body")).count()!=1 { return Err(INVALID.into()); }
    let mut blocked = HashSet::new();
    let mut ranges = HashSet::new();
    let mut fields = 0usize;
    let mut hidden_until = 0usize;
    for n in root.descendants().filter(Node::is_element) {
        let name = n.tag_name().name();
        if n.tag_name().namespace()!=Some(W) {
            if matches!(name,"conflictIns"|"conflictDel") || name.starts_with("customXmlConflict") && name.contains("Range") { return Err(PROTECTED.into()); }
            continue;
        }
        if matches!(name,"fldChar"|"bookmarkStart"|"bookmarkEnd"|"commentRangeStart"|"commentRangeEnd"|"permStart"|"permEnd") &&
            n.ancestors().any(|a|a.has_tag_name(("http://schemas.openxmlformats.org/markup-compatibility/2006","AlternateContent"))) {
            // Choice and Fallback are alternatives, not consecutive events in one story.
            return Err(SPECIAL.into());
        }
        match name {
            "p" if fields!=0 || !ranges.is_empty() || n.range().start<hidden_until => { blocked.insert(n.range().start); },
            // Continuation cells have no displayable text of their own. Table and row
            // properties precede their content, so skip their ranges in this same pass.
            "vMerge"|"hMerge" if attr(n,"val")!=Some("restart") => {
                if let Some(tc)=n.parent_element().filter(|v|w(*v,"tcPr")).and_then(|v|v.parent_element()).filter(|v|w(*v,"tc")) {
                    hidden_until=hidden_until.max(tc.range().end);
                }
            },
            "hidden" if !matches!(attr(n,"val"),Some("0"|"false"|"off")) => {
                if let Some(tr)=n.parent_element().filter(|v|w(*v,"trPr")).and_then(|v|v.parent_element()).filter(|v|w(*v,"tr")) {
                    hidden_until=hidden_until.max(tr.range().end);
                }
            },
            "ins"|"del"|"delText"|"delInstrText"|"cellIns"|"cellDel"|"cellMerge"|"numberingChange"|"documentProtection"|"writeProtection" => return Err(PROTECTED.into()),
            name if name.starts_with("moveFrom") || name.starts_with("moveTo") || name.ends_with("PrChange") || name.ends_with("GridChange") || name.starts_with("customXml") && name.contains("Range") => return Err(PROTECTED.into()),
            "fldChar" => match attr(n,"fldCharType") {
                Some("begin") => fields+=1,
                Some("separate") if fields>0 => (),
                Some("end") if fields>0 => fields-=1,
                _ => return Err(SPECIAL.into()),
            },
            "bookmarkStart"|"commentRangeStart"|"permStart" => {
                if !ranges.insert((name.strip_suffix("Start").unwrap(),attr(n,"id").ok_or(INVALID)?)) { return Err(SPECIAL.into()); }
            },
            "bookmarkEnd"|"commentRangeEnd"|"permEnd" => {
                if !ranges.remove(&(name.strip_suffix("End").unwrap(),attr(n,"id").ok_or(INVALID)?)) { return Err(SPECIAL.into()); }
            },
            _ => (),
        }
    }
    if fields!=0 || !ranges.is_empty() { return Err(SPECIAL.into()); }
    Ok(blocked)
}

fn layout_only(n: Node) -> bool {
    n.children().all(|c|c.is_element() || c.is_text() && c.text().unwrap_or("").trim().is_empty())
}
fn properties(n: Node) -> bool {
    // Preserve familiar formatting verbatim; never silently ignore a substantive
    // descendant inside a property branch (e.g. section properties or a revision).
    n.descendants().filter(Node::is_element).all(|c| c.tag_name().namespace()==Some(W) && matches!(c.tag_name().name(),
        "pPr"|"rPr"|"pStyle"|"keepNext"|"keepLines"|"pageBreakBefore"|"framePr"|"widowControl"|"numPr"|"ilvl"|"numId"|
        "suppressLineNumbers"|"pBdr"|"top"|"left"|"bottom"|"right"|"between"|"bar"|"shd"|"tabs"|"tab"|"suppressAutoHyphens"|
        "kinsoku"|"wordWrap"|"overflowPunct"|"topLinePunct"|"autoSpaceDE"|"autoSpaceDN"|"bidi"|"adjustRightInd"|"snapToGrid"|
        "spacing"|"ind"|"contextualSpacing"|"mirrorIndents"|"suppressOverlap"|"jc"|"textDirection"|"textAlignment"|"textboxTightWrap"|
        "outlineLvl"|"divId"|"cnfStyle"|"rStyle"|"rFonts"|"b"|"bCs"|"i"|"iCs"|"caps"|"smallCaps"|"strike"|"dstrike"|"outline"|
        "shadow"|"emboss"|"imprint"|"noProof"|"color"|"w"|"kern"|"position"|"sz"|"szCs"|"highlight"|"u"|"effect"|"bdr"|"fitText"|
        "vertAlign"|"rtl"|"cs"|"em"|"lang"|"eastAsianLayout"))
}
fn plain_run(r: Node) -> bool {
    if !w(r,"r") || !layout_only(r) { return false; }
    children(r).all(|c| {
        if w(c,"rPr") { return properties(c); }
        if w(c,"t") {
            return c.children().all(|v|v.is_text()) && c.children().count()<=1 && c.attributes().all(|a|a.namespace()==Some("http://www.w3.org/XML/1998/namespace") && a.name()=="space");
        }
        c.first_child().is_none() && ((w(c,"tab") || w(c,"cr")) && c.attributes().len()==0 || w(c,"br") && c.attributes().all(|a|a.namespace()==Some(W) && a.name()=="type" && a.value()=="textWrapping"))
    })
}
fn plain_paragraph(p: Node) -> bool {
    let mut parts = children(p);
    while let Some(n) = parts.next() {
        if w(n, "bookmarkStart") {
            // Word/WPS can leave a zero-width cursor bookmark in an ordinary paragraph.
            // Nothing between this pair is rewritten; real ranges and table-column bookmarks stay read-only.
            let Some(end) = parts.next() else { return false; };
            if !w(end, "bookmarkEnd") || attr(n, "id").is_none() || attr(end, "id") != attr(n, "id")
                || n.first_child().is_some() || end.first_child().is_some()
                || !n.attributes().all(|a| a.namespace() == Some(W) && matches!(a.name(), "id" | "name"))
                || !end.attributes().all(|a| a.namespace() == Some(W) && a.name() == "id") {
                return false;
            }
        } else if !(if w(n, "pPr") { properties(n) } else { plain_run(n) }) {
            return false;
        }
    }
    true
}
pub(crate) fn editable_paragraph(p: Node) -> bool {
    if !w(p,"p") { return false; }
    // Only the main document body and regular table cells, including nested tables;
    // never a text box, sdtContent, revision wrapper, alternate branch or header.
    let mut a = p.parent_element();
    while let Some(tc) = a.filter(|n|w(*n,"tc")) {
        a = tc.parent_element().filter(|n|w(*n,"tr")).and_then(|n|n.parent_element()).filter(|n|w(*n,"tbl")).and_then(|n|n.parent_element());
    }
    a.filter(|n|w(*n,"body")).and_then(|n|n.parent_element()).is_some_and(|n|w(n,"document") && n==p.document().root_element())
        && layout_only(p) && plain_paragraph(p)
}
fn slots<'a,'i>(p: Node<'a,'i>) -> impl Iterator<Item=Node<'a,'i>> {
    children(p).filter(|n|w(*n,"r")).flat_map(children).filter(|n|!w(*n,"rPr"))
}
fn token<'a>(n: Node<'a,'_>) -> &'a str {
    if w(n,"t") { n.text().unwrap_or("") } else if w(n,"tab") { "\t" } else { "\n" }
}
fn allowed(p: Node, blocked: &HashSet<usize>) -> bool { !blocked.contains(&p.range().start) && editable_paragraph(p) }

pub(crate) fn preview_body(path: &Path) -> Res<String> {
    let source = transaction::source(path,"docx")?;
    let (_,s) = load(&source)?;
    Ok(s)
}
fn parse_body(s: &str) -> Res<(roxmltree::Document<'_>,HashSet<usize>)> {
    let d = xml(s)?;
    let blocked = blocked_paragraphs(d.root_element())?;
    Ok((d,blocked))
}
pub(crate) fn editable_body(raw: &str) -> Res<(roxmltree::Document<'_>,HashSet<usize>)> {
    let (d,blocked) = parse_body(utf8(raw)?)?;
    if !d.descendants().any(|p|w(p,"p") && allowed(p,&blocked)) { return Err(SPECIAL.into()); }
    Ok((d,blocked))
}
pub(crate) fn inspect(path: &Path, request: Inspect) -> Res<String> {
    if super::legacy::ext(path)==Some("doc") { return super::legacy::inspect_word(path, request); }
    let source = transaction::source(path,"docx")?;
    check_revision(path,&request.revision)?;
    let (_zip,s) = load(&source)?;
    let (d,blocked) = parse_body(utf8(&s)?)?;
    let p = d.descendants().find(|n|w(*n,"p") && n.range().start==request.paragraph).filter(|p|allowed(*p,&blocked)).ok_or(SPECIAL)?;
    let text = slots(p).map(token).collect();
    check_revision(path,&request.revision)?;
    Ok(text)
}

fn normalize(s: &str) -> Res<Cow<'_,str>> {
    if s.chars().any(|c|c<' ' && !matches!(c,'\t'|'\r'|'\n') || matches!(c,'\u{fffe}'|'\u{ffff}')) { return Err("段落含不支持的控制字符".into()); }
    if !s.contains('\r') { return Ok(Cow::Borrowed(s)); }
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c=='\r' { if chars.peek()==Some(&'\n') { chars.next(); } out.push('\n'); } else { out.push(c); }
    }
    Ok(Cow::Owned(out))
}

fn emit(out: &mut String, pieces: &[&str]) -> Res<()> {
    if (out.len()+pieces.iter().map(|s|s.len()).sum::<usize>()) as u64>package::XML_LIMIT { return Err(BIG.into()); }
    for &s in pieces { out.push_str(s); }
    Ok(())
}
fn fragment(out: &mut String, text: &str, ns: &str) -> Res<()> {
    let mut rest = text;
    while !rest.is_empty() {
        let i = rest.find(['\t','\n']).unwrap_or(rest.len());
        if i!=0 {
            emit(out,&["<",ns,"t xml:space=\"preserve\">"])?;
            let mut s=&rest[..i];
            while let Some(j)=s.find(['<','>','&','\r']) {
                let escaped=match s.as_bytes()[j] { b'<'=>"&lt;",b'>'=>"&gt;",b'&'=>"&amp;",_=>"&#13;" };
                emit(out,&[&s[..j],escaped])?; s=&s[j+1..];
            }
            emit(out,&[s,"</",ns,"t>"])?;
        }
        if i==rest.len() { break; }
        let tag = if rest.as_bytes()[i]==b'\t' { "tab" } else { "br" };
        emit(out,&["<",ns,tag,"/>"])?;
        rest=&rest[i+1..];
    }
    Ok(())
}

fn append(s: &str, n: Node, mut content: String) -> Patch {
    let r=n.range(); let end=open_end(s,n);
    if s.as_bytes()[end-1]==b'/' {
        content.insert(0,'>'); content.push_str("</"); content.push_str(prefix(s,n)); content.push_str(n.tag_name().name()); content.push('>');
        (end-1..end+1,content)
    } else {
        let pos=r.start+s[r.clone()].rfind("</").unwrap(); (pos..pos,content)
    }
}

fn edit(s: &str, p: Node, text: &str, patches: &mut Vec<Patch>) -> Res<()> {
    let old: String=slots(p).map(token).collect();
    if text==old { return Ok(()); }
    if old.is_empty() {
        let r=children(p).find(|n|w(*n,"r")); let n=r.unwrap_or(p); let ns=prefix(s,n);
        let mut add=if r.is_some() {String::new()} else { format!("<{ns}r>") };
        fragment(&mut add,text,ns)?;
        if r.is_none() { add.push_str(&format!("</{ns}r>")); }
        patches.push(append(s,n,add)); return Ok(());
    }
    // A single replacement between the common Unicode-scalar prefix/suffix. Never cut
    // UTF-8 bytes or redistribute an unaffected suffix into a different style's run.
    let start: usize=old.chars().zip(text.chars()).take_while(|(a,b)|a==b).map(|(a,_)|a.len_utf8()).sum();
    let suffix: usize=old[start..].chars().rev().zip(text[start..].chars().rev()).take_while(|(a,b)|a==b).map(|(a,_)|a.len_utf8()).sum();
    let end=old.len()-suffix; let mid=&text[start..text.len()-suffix];
    let mut pos=0; let mut inserted=false;
    for n in slots(p) {
        let v=token(n); let lo=pos; pos+=v.len();
        if v.is_empty() { continue; }
        let replace=lo<end && pos>start;
        // At an insertion boundary inherit the preceding run (or the first at offset 0).
        let anchor=!inserted && (replace || start==end && lo<=start && start<=pos);
        if !replace && !anchor { continue; }
        let ns=prefix(s,n.parent_element().unwrap()); let mut value=String::new();
        fragment(&mut value,&v[..start.saturating_sub(lo).min(v.len())],ns)?;
        if anchor { fragment(&mut value,mid,ns)?; inserted=true; }
        fragment(&mut value,&v[end.saturating_sub(lo).min(v.len())..],ns)?;
        patches.push((n.range(),value));
    }
    Ok(())
}

pub(crate) fn save(path: &Path, request: Save) -> Res<()> {
    if super::legacy::ext(path)==Some("doc") { return super::legacy::save_word(path, request); }
    let dest=request.destination.as_deref().map(Path::new);
    if let Some(d)=dest { transaction::name(d,"docx")?; }
    if request.changes.len()>4096 || request.changes.is_empty() && dest.is_none() { return Err("覆盖保存需要至少一项修改，每次最多可保存 4096 个段落".into()); }
    let mut inputs=HashMap::with_capacity(request.changes.len()); let mut bytes=0usize;
    for c in &request.changes {
        bytes=bytes.saturating_add(c.text.len());
        if bytes>8*1024*1024 { return Err("本次修改超过 8 MiB，请分批保存".into()); }
        if inputs.insert(c.paragraph,normalize(&c.text)?).is_some() { return Err("同一段落不能重复提交，请重新打开预览".into()); }
    }
    let _lock=if dest.is_none() {Some(transaction::lock(path,"docx")?)} else {None};
    let source=transaction::source(path,"docx")?;
    check_revision(path,&request.revision)?;
    if dest.is_none() && source.metadata().map_err(ioerr)?.permissions().readonly() { return Err("源文件为只读，请选择另存为".into()); }
    let (zip,raw)=load(&source)?;
    let s=utf8(&raw)?; let (d,blocked)=parse_body(s)?;
    let mut patches=Vec::new(); let mut any=false; let mut added=0usize;
    for p in d.descendants().filter(|n|w(*n,"p")) {
        if let Some(text)=inputs.remove(&p.range().start) {
            if !allowed(p,&blocked) { return Err(SPECIAL.into()); }
            let first=patches.len(); edit(s,p,&text,&mut patches)?;
            added+=patches[first..].iter().map(|(_,v)|v.len()).sum::<usize>();
            if added as u64>package::XML_LIMIT { return Err(BIG.into()); }
            any=true;
        } else if !any && inputs.is_empty() { any=allowed(p,&blocked); }
        if any && inputs.is_empty() { break; }
    }
    if !inputs.is_empty() || !any { return Err(SPECIAL.into()); }
    drop(d);
    let mut parts=HashMap::new();
    if !patches.is_empty() {
        let removed:usize=patches.iter().map(|(r,_)|r.len()).sum();
        let size=raw.len()-removed+added;
        if size as u64>package::XML_LIMIT { return Err(BIG.into()); }
        // Validate the edited part against the same bounded parser before publication:
        // even a small byte input containing thousands of tabs can inflate its node count.
        let mut result=Vec::with_capacity(size); let bom=raw.len()-s.len();
        result.extend_from_slice(&raw.as_bytes()[..bom]); apply(&mut result,s,&mut patches)?;
        let result=String::from_utf8(result).map_err(ioerr)?;
        xml(utf8(&result)?)?;
        parts.insert(MAIN.to_owned(),result);
    } else if dest.is_none() { return check_revision(path,&request.revision); }
    drop(raw); drop(patches);
    let target=dest.unwrap_or(path); let (temp,file)=transaction::temp(target)?;
    let file=package::write_zip(zip,file,parts,|_,_,s,out|out.write_all(s.as_bytes()).map_err(ioerr))?;
    if dest.is_none() { transaction::permissions(&source,&file)?; }
    file.sync_all().map_err(ioerr)?; drop(file);
    transaction::publish(temp,target,dest.is_none(),source,||check_revision(path,&request.revision))
}
