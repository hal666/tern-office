use super::*;
use std::{borrow::Cow, collections::HashSet, fmt::Write as _};

const FORMULA: &str = "公式、数组/共享公式及其结果区域不可轻编辑";
const SPECIAL: &str = "此单元格含富文本、日期类型、布尔值、错误或特殊元数据，请使用 WPS 或 Excel 修改";
const BLANK: &str = "仅能填入已有行和工作表使用范围内的空格；不能新增行或列";
pub(super) struct Plan { pub patches: Vec<Patch>, pub inspected: Option<String>, pub changed_shared: bool }

type Rect = (Coord, Coord);
fn address(s: &str) -> Res<Coord> {
    let s = s.strip_prefix('$').unwrap_or(s);
    let n = s.bytes().take_while(u8::is_ascii_alphabetic).count();
    if n==0 || n>3 { return Err(INVALID.into()); }
    let col = s.as_bytes()[..n].iter().fold(0u32, |c,b| c*26+u32::from(b.to_ascii_uppercase()-b'A'+1));
    let row = s[n..].strip_prefix('$').unwrap_or(&s[n..]);
    if row.starts_with('0') || !row.bytes().all(|b|b.is_ascii_digit()) { return Err(INVALID.into()); }
    coord(row.parse().map_err(|_|INVALID)?,col)
}
fn range(s: &str) -> Res<Rect> {
    let (a,b) = s.split_once(':').unwrap_or((s,s));
    let (a,b) = (address(a)?,address(b)?);
    if a.0>b.0 || a.1>b.1 { return Err(INVALID.into()); }
    Ok((a,b))
}
fn inside((a,b): Rect, (r,c): Coord) -> bool { (a.0..=b.0).contains(&r) && (a.1..=b.1).contains(&c) }

// OOXML's dimension is optional. Infer its bounds only when inserting into a gap:
// inspecting or changing an existing cell never needs to walk the other rows' cells.
fn used_cells(data: Node) -> Res<Rect> {
    let mut lo = (u32::MAX, u32::MAX);
    let mut hi = (0, 0);
    for row in children(data).filter(|n| is(*n, "row")) {
        let row_no: u32 = row.attribute("r").ok_or(INVALID)?.parse().map_err(|_| INVALID)?;
        for cell in children(row).filter(|n| is(*n, "c")) {
            let (r, c) = address(cell.attribute("r").ok_or(INVALID)?)?;
            if r != row_no { return Err(INVALID.into()); }
            lo = (lo.0.min(r), lo.1.min(c));
            hi = (hi.0.max(r), hi.1.max(c));
        }
    }
    if hi.0 == 0 { return Err(BLANK.into()); }
    Ok((lo, hi))
}
fn reference((row,mut col): Coord) -> String {
    let mut b = [0u8;3];
    let mut pos = 3;
    while col>0 { pos-=1; col-=1; b[pos]=b'A'+(col%26) as u8; col/=26; }
    format!("{}{row}",std::str::from_utf8(&b[pos..]).unwrap())
}
fn restrictions(root: Node, inputs: &Inputs) -> Res<()> {
    let reject_range = |s:&str, why:&str| -> Res<()> {
        let (a,b) = range(s)?;
        if inputs.range(a..=b).any(|(&(_,c),_)|(a.1..=b.1).contains(&c)) { Err(why.to_owned()) } else { Ok(()) }
    };
    for n in root.descendants().filter(Node::is_element) {
        match n.tag_name().name() {
            "sheetProtection"|"protectedRanges" => return Err("工作表受保护，请在 WPS 或 Excel 中取消保护后重试".into()),
            "AlternateContent"|"tableParts"|"pivotTableParts"|"dynamicArrayProperties"|"scenarios" => return Err("此工作表含兼容分支或特殊数据区域，请在 WPS 或 Excel 中编辑".into()),
            "mergeCell" => reject_range(n.attribute("ref").ok_or(INVALID)?,"不可编辑合并单元格（含左上角），请在 WPS 或 Excel 中编辑")?,
            "hyperlink" => reject_range(n.attribute("ref").ok_or(INVALID)?,"带超链接的单元格仅支持预览")?,
            "dataValidation" => {
                let refs = n.attribute("sqref").or_else(||children(n).find(|c|c.tag_name().name()=="sqref").and_then(|c|c.text())).ok_or(INVALID)?;
                for r in refs.split_ascii_whitespace() { reject_range(r,"带数据验证的单元格仅支持预览")?; }
            }
            "f" if is(n,"f") => {
                if let Some(r) = n.attribute("ref") { reject_range(r,FORMULA)?; }
                else if matches!(n.attribute("t"),Some("array"|"dataTable")) || n.attribute("t")==Some("shared") && n.text().is_some_and(|t|!t.is_empty()) { return Err(FORMULA.into()); }
            }
            _ => ()
        }
    }
    Ok(())
}
pub(super) fn eligible(s: &str) -> Res<()> {
    let doc = xml(s)?;
    let root = doc.root_element();
    if !is(root,"worksheet") { return Err(INVALID.into()); }
    only(root,"sheetData")?;
    restrictions(root,&Inputs::new())
}
fn markup(n: Node) -> bool { n.children().any(|c|!c.is_element() && !(c.is_text() && c.text().unwrap_or("").trim().is_empty())) }
fn escape_at(s: &[u8]) -> bool {
    s.len()>=7 && s[0]==b'_' && s[1]==b'x' && s[6]==b'_' && s[2..6].iter().all(u8::is_ascii_hexdigit)
}
fn decoded(text: String) -> Res<String> {
    if !text.as_bytes().windows(7).any(escape_at) { valid_text(&text)?; return Ok(text); }
    let mut units = Vec::with_capacity(text.len().min(32767));
    let mut s = text.as_str();
    while !s.is_empty() {
        if escape_at(s.as_bytes()) {
            units.push(u16::from_str_radix(&s[2..6],16).map_err(|_|SPECIAL)?); s=&s[7..];
        } else {
            let ch=s.chars().next().unwrap(); let mut b=[0;2]; units.extend_from_slice(ch.encode_utf16(&mut b)); s=&s[ch.len_utf8()..];
        }
        if units.len()>32767 { return Err(SPECIAL.into()); }
    }
    let text=String::from_utf16(&units).map_err(|_|SPECIAL)?; valid_text(&text)?; Ok(text)
}
pub(super) fn plain_string(n: Node) -> Res<String> {
    if n.attributes().len()!=0 || markup(n) { return Err(SPECIAL.into()); }
    let mut el=children(n);
    let Some(t)=el.next() else { return Ok(String::new()); };
    if !is(t,"t") || el.next().is_some() || t.children().any(|c|!c.is_text())
        || t.attributes().any(|a|a.namespace()!=Some("http://www.w3.org/XML/1998/namespace") || a.name()!="space") { return Err(SPECIAL.into()); }
    let s: String=t.children().filter_map(|c|c.text()).collect();
    decoded(s)
}
pub(super) fn valid_text(s:&str) -> Res<()> {
    if s.encode_utf16().count()>32767 { return Err("单元格文本不能超过 32767 个 UTF-16 单元".into()); }
    if s.chars().any(|c| matches!(c,'\u{fffe}'|'\u{ffff}') || c<' ' && !matches!(c,'\t'|'\r'|'\n')) { return Err("单元格含不支持的控制字符，请移除后重试".into()); }
    Ok(())
}
// General/number cells use only unambiguous decimal/scientific input. Conservative Excel
// precision and exponent bounds keep account numbers and under/overflow out of binary floats.
pub(super) fn ordinary(s:&str) -> bool {
    let unsigned=s.strip_prefix(['+','-']).unwrap_or(s);
    let (mant,exp)=unsigned.split_once(['e','E']).map_or((unsigned,None),|(m,e)|(m,Some(e)));
    if let Some(e)=exp { let digits=e.strip_prefix(['+','-']).unwrap_or(e); if digits.is_empty() || !digits.bytes().all(|b|b.is_ascii_digit()) { return false; } }
    let (integer,frac)=mant.split_once('.').unwrap_or((mant,""));
    if integer.is_empty() && frac.is_empty() || integer.starts_with('0') && integer.len()>1 || !integer.bytes().chain(frac.bytes()).all(|b|b.is_ascii_digit()) { return false; }
    let significant=integer.bytes().chain(frac.bytes()).skip_while(|b|*b==b'0').count();
    if significant>15 {return false;}
    s.parse::<f64>().is_ok_and(|n| (n==0.0 && significant==0) || n.is_normal() && n.abs()<=9.99999999999999e307)
}
pub(super) fn text_xml(s:&str,out:&mut String) {
    let mut rest=s;
    while !rest.is_empty() {
        let c=rest.chars().next().unwrap();
        match c {
            '&'=>out.push_str("&amp;"), '<'=>out.push_str("&lt;"), '>'=>out.push_str("&gt;"), '\r'=>out.push_str("&#13;"),
            '_' if escape_at(rest.as_bytes()) => out.push_str("_x005F_"), _=>out.push(c),
        }
        rest=&rest[c.len_utf8()..];
    }
}
enum Old<'a> { Text(String), Number(&'a str), Shared(usize), Blank }
fn old<'a>(n:Node<'a,'_>) -> Res<Old<'a>> {
    if children(n).any(|f|is(f,"f")) {return Err(FORMULA.into());}
    if markup(n) || n.attributes().any(|a|a.namespace().is_some() || !matches!(a.name(),"r"|"s"|"t")) { return Err(SPECIAL.into()); }
    let mut el=children(n);
    let val=el.next();
    if el.next().is_some() {return Err(SPECIAL.into());}
    let ty=n.attribute("t").unwrap_or("n");
    if ty=="inlineStr" { return match val { Some(v) if is(v,"is")=>Ok(Old::Text(plain_string(v)?)), None=>Ok(Old::Blank), _=>Err(SPECIAL.into()) }; }
    if !matches!(ty,"n"|"s") {return Err(SPECIAL.into());}
    let value=match val {
        Some(v) if is(v,"v") && v.attributes().len()==0 && v.children().all(|c|c.is_text()) && v.children().count()<=1 => v.text().unwrap_or(""),
        None=>"", _=>return Err(SPECIAL.into()),
    };
    if ty=="s" {return Ok(Old::Shared(value.parse().map_err(|_|INVALID)?));}
    if value.is_empty() {return Ok(Old::Blank);}
    if !value.parse::<f64>().is_ok_and(f64::is_finite) {return Err(SPECIAL.into());}
    Ok(Old::Number(value))
}
#[derive(Clone,Copy)]
enum Location<'a,'i> { Existing(Node<'a,'i>), Gap { row:Node<'a,'i>, pos:usize, closed:bool } }
fn rendered(s:&str, loc:Location, at:Coord, text:&str, numeric:bool) -> String {
    let mut out=String::new();
    let p=match loc {
        Location::Existing(n)=>{
            let start=n.range().start;
            let end=insertion(s,n);
            if let Some(a)=n.attribute_node("t") { let r=a.range(); out.push_str(&s[start..r.start]); out.push_str(&s[r.end..end]); }
            else {out.push_str(&s[start..end]);}
            prefix(s,n)
        }
        Location::Gap{row,..}=>{let p=prefix(s,row); let _=write!(out,"<{p}c r=\"{}\"",reference(at)); p}
    };
    if text.is_empty() {out.push_str("/>");}
    else if numeric { let _=write!(out,"><{p}v>{text}</{p}v></{p}c>"); }
    else {
        let _=write!(out," t=\"inlineStr\"><{p}is><{p}t xml:space=\"preserve\">");
        text_xml(text,&mut out);
        let _=write!(out,"</{p}t></{p}is></{p}c>");
    }
    out
}
fn style_id(s:&str) -> Res<usize> { s.parse().map_err(|_|INVALID.into()) }

pub(super) fn plan(s:&str, inputs:&Inputs, styles:&[bool], shared:impl FnOnce(&HashSet<usize>)->Res<HashMap<usize,String>>) -> Res<Plan> {
    let d=xml(s)?;
    let root=d.root_element();
    if !is(root,"worksheet") {return Err(INVALID.into());}
    restrictions(root,inputs)?;
    let data=only(root,"sheetData")?;
    let mut dimension=children(root).find(|n|is(*n,"dimension")).map(|n|range(n.attribute("ref").ok_or(INVALID)?)).transpose()?;
    let mut colstyles=Vec::new();
    for n in children(root).filter(|n|is(*n,"cols")).flat_map(children) {
        if let Some(style)=n.attribute("style") {
            let lo=n.attribute("min").and_then(|v|v.parse::<u32>().ok()).ok_or(INVALID)?;
            let hi=n.attribute("max").and_then(|v|v.parse::<u32>().ok()).ok_or(INVALID)?;
            colstyles.push((lo..=hi,style_id(style)?));
        }
    }
    let mut items=Vec::with_capacity(inputs.len());
    let mut ids=HashSet::new();
    let mut prev=0;
    for row in children(data) {
        if !is(row,"row") {return Err(INVALID.into());}
        let r:u32=row.attribute("r").and_then(|v|v.parse().ok()).ok_or(INVALID)?;
        if r<=prev || r>1_048_576 {return Err(INVALID.into());} prev=r;
        let mut wanted=inputs.range((r,1)..=(r,16_384)).peekable();
        if wanted.peek().is_none() { continue; }
        let rowstyle=if matches!(row.attribute("customFormat"),Some("1"|"true")) { row.attribute("s").map(style_id).transpose()? } else { None };
        let mut cells=Vec::new();
        let mut last=0;
        let mut ext=false;
        for n in children(row) {
            if is(n,"extLst") && !ext {ext=true;continue;}
            if !is(n,"c") || ext {return Err(INVALID.into());}
            let (cr,c)=address(n.attribute("r").ok_or(INVALID)?)?;
            if cr!=r || c<=last {return Err(INVALID.into());} last=c;
            cells.push((c,n));
        }
        for (&at,&requested) in wanted {
            let c=at.1;
            let (loc,value,style)=match cells.binary_search_by_key(&c,|(col,_)|*col) {
                Ok(i)=>{let n=cells[i].1; (Location::Existing(n), old(n)?, n.attribute("s").map(style_id).transpose()?)},
                Err(i)=>{
                    let bounds = match dimension {
                        Some(bounds) => bounds,
                        None => *dimension.insert(used_cells(data)?),
                    };
                    if !inside(bounds, at) {return Err(BLANK.into());}
                    if let Some(spans)=row.attribute("spans") {
                        let (lo,hi)=spans.split_once(':').ok_or(INVALID)?;
                        if !(lo.parse::<u32>().map_err(|_|INVALID)?..=hi.parse::<u32>().map_err(|_|INVALID)?).contains(&c) {return Err(BLANK.into());}
                    }
                    let end=open_end(s,row);
                    let closed=s.as_bytes()[end-1]==b'/';
                    let pos=if closed {end-1} else {cells.get(i).map(|(_,n)|n.range().start).or_else(||cells.last().map(|(_,n)|n.range().end)).unwrap_or(end+1)};
                    (Location::Gap{row,pos,closed},Old::Blank,None)
                }
            };
            if let Old::Shared(i)=value {ids.insert(i);}
            let style=style.or(rowstyle).or_else(||colstyles.iter().rev().find(|(span,_)|span.contains(&c)).map(|v|v.1)).unwrap_or(0);
            items.push((at,requested,loc,value,*styles.get(style).ok_or(INVALID)?));
        }
    }
    if items.len()!=inputs.len() {return Err(BLANK.into());}
    let strings=if ids.is_empty() { HashMap::new() } else { shared(&ids)? };
    let mut plan=Plan { patches:Vec::new(),inspected:None,changed_shared:false };
    let mut empty_rows=BTreeMap::<usize,(&str,String)>::new();
    for (at,requested,loc,value,force_text) in items {
        let is_text=matches!(value,Old::Text(_)|Old::Shared(_));
        let was_shared=matches!(value,Old::Shared(_));
        let blank=matches!(value,Old::Blank);
        let raw=match value { Old::Text(t)=>Cow::Owned(t), Old::Shared(i)=>Cow::Borrowed(strings.get(&i).ok_or(INVALID)?.as_str()), Old::Number(n)=>Cow::Borrowed(n), Old::Blank=>Cow::Borrowed("") };
        let Some(text)=requested else {plan.inspected=Some(raw.into_owned()); continue;};
        if text==raw && (!text.is_empty() || blank) {continue;}
        let cell=rendered(s,loc,at,text,!is_text && !force_text && ordinary(text));
        match loc {
            Location::Existing(n)=>plan.patches.push((n.range(),cell)),
            Location::Gap{row,pos,closed:true}=>empty_rows.entry(pos).or_insert_with(||(prefix(s,row),String::new())).1.push_str(&cell),
            Location::Gap{pos,..}=>plan.patches.push((pos..pos,cell)),
        }
        plan.changed_shared |= was_shared;
    }
    for (pos,(p,cells)) in empty_rows {plan.patches.push((pos..pos+2,format!(">{cells}</{p}row>")));}
    Ok(plan)
}
