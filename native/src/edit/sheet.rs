use super::*;
use crate::xlsx::sheet as xs;
use quick_xml::{events::{BytesStart, Event}, Reader};
use std::{borrow::Cow, collections::HashSet, fmt::Write as _};

const FORMULA: &str = "公式、数组/共享公式及其结果区域不可轻编辑";
const SPECIAL: &str = "此单元格含富文本、日期类型、布尔值、错误或特殊元数据，请使用 WPS 或 Excel 修改";
const BLANK: &str = "仅能填入已有行和工作表使用范围内的空格；不能新增行或列";
pub(super) struct Plan { pub patches: Vec<Patch>, pub inspected: Option<String>, pub changed_shared: bool }

type Rect = (Coord, Coord);
fn address(s: &str) -> Res<Coord> { let (r, c) = xs::parse_ref(s.as_bytes()).ok_or(INVALID)?; Ok((r, c + 1)) }
fn range(s: &str) -> Res<Rect> { let (a, b) = s.split_once(':').unwrap_or((s, s)); let (a, b) = (address(a)?, address(b)?); if a.0 > b.0 || a.1 > b.1 { Err(INVALID.into()) } else { Ok((a, b)) } }
fn inside((a, b): Rect, (r, c): Coord) -> bool { (a.0..=b.0).contains(&r) && (a.1..=b.1).contains(&c) }
fn reference((row, col): Coord) -> String { format!("{}{row}", xs::col_letters(col - 1)) }

fn used_cells(data: Node) -> Res<Rect> {
    let (mut lo, mut hi) = ((u32::MAX, u32::MAX), (0, 0));
    for row in children(data).filter(|n| is(*n, "row")) {
        let rno: u32 = row.attribute("r").ok_or(INVALID)?.parse().map_err(|_| INVALID)?;
        for cell in children(row).filter(|n| is(*n, "c")) {
            let (r, c) = address(cell.attribute("r").ok_or(INVALID)?)?; if r != rno { return Err(INVALID.into()); }
            lo = (lo.0.min(r), lo.1.min(c)); hi = (hi.0.max(r), hi.1.max(c));
        }
    }
    if hi.0 == 0 { Err(BLANK.into()) } else { Ok((lo, hi)) }
}
fn check_rect(s: &str, target: Option<Coord>, inputs: Option<&Inputs>, why: &str) -> Res<()> {
    let (a, b) = range(s)?;
    if target.is_some_and(|at| inside((a, b), at)) || inputs.is_some_and(|inp| inp.range(a..=b).any(|(&(_, c), _)| (a.1..=b.1).contains(&c))) { Err(why.into()) } else { Ok(()) }
}
fn restrictions(root: Node, inputs: &Inputs) -> Res<()> {
    for n in root.descendants().filter(Node::is_element) {
        match n.tag_name().name() {
            "sheetProtection" | "protectedRanges" => return Err("工作表受保护，请在 WPS 或 Excel 中取消保护后重试".into()),
            "AlternateContent" | "tableParts" | "pivotTableParts" | "dynamicArrayProperties" | "scenarios" => return Err("此工作表含兼容分支或特殊数据区域，请在 WPS 或 Excel 中编辑".into()),
            "mergeCell" => check_rect(n.attribute("ref").ok_or(INVALID)?, None, Some(inputs), "不可编辑合并单元格（含左上角），请在 WPS 或 Excel 中编辑")?,
            "hyperlink" => check_rect(n.attribute("ref").ok_or(INVALID)?, None, Some(inputs), "带超链接的单元格仅支持预览")?,
            "dataValidation" => {
                let refs = n.attribute("sqref").or_else(|| children(n).find(|c| c.tag_name().name() == "sqref").and_then(|c| c.text())).ok_or(INVALID)?;
                for r in refs.split_ascii_whitespace() { check_rect(r, None, Some(inputs), "带数据验证的单元格仅支持预览")?; }
            }
            "f" if is(n, "f") => if let Some(r) = n.attribute("ref") { check_rect(r, None, Some(inputs), FORMULA)?; }
                else if matches!(n.attribute("t"), Some("array" | "dataTable")) || n.attribute("t") == Some("shared") && n.text().is_some_and(|t| !t.is_empty()) { return Err(FORMULA.into()); },
            _ => ()
        }
    }
    Ok(())
}
fn attr_val<'a>(e: &'a BytesStart<'a>, key: &[u8]) -> Res<Option<Cow<'a, str>>> {
    for a in e.attributes() { let a = a.map_err(|_| INVALID)?; if a.key.as_ref() == key { return Ok(Some(a.unescape_value().map_err(|_| INVALID)?)); } }
    Ok(None)
}
pub(super) fn eligible(s: &str) -> Res<()> { stream_sheet(s, None, |_| unreachable!()).map(|_| ()) }
pub(super) fn inspect_stream(s: &str, target: Coord, shared: impl FnOnce(usize) -> Res<String>) -> Res<String> { stream_sheet(s, Some(target), shared)?.ok_or_else(|| INVALID.into()) }

fn stream_sheet(s: &str, target: Option<Coord>, shared: impl FnOnce(usize) -> Res<String>) -> Res<Option<String>> {
    let mut r = Reader::from_str(s);
    let (mut depth, mut elems, mut sheet_data, mut in_sd) = (0usize, 0usize, 0u32, false);
    let (mut prev_row, mut cur_row, mut in_trow, mut trow_ext, mut trow_last, mut trow_spans) = (0u32, 0u32, false, false, 0u32, None::<String>);
    let (mut in_tcell, mut t_ty, mut t_kids, mut t_vtag, mut t_buf) = (false, String::new(), 0u8, 0u8, String::new());
    let (mut found_cell, mut found_row, mut dim, mut u_lo, mut u_hi) = (None::<Old<'static>>, false, None::<Rect>, (u32::MAX, u32::MAX), (0u32, 0u32));
    let (mut in_dv, mut dv_sqref, mut in_sqref, mut in_sf, mut sf_txt, mut dv_buf, mut pfx) = (false, false, false, false, false, String::new(), None::<Option<Vec<u8>>>);
    loop {
        let ev = r.read_event().map_err(|e| format!("无法安全解析 Office XML：{e}"))?;
        match ev {
            Event::DocType(_) => return Err("无法安全解析 Office XML：不允许 DTD".into()),
            Event::Start(ref e) | Event::Empty(ref e) => {
                let empty = matches!(ev, Event::Empty(_)); elems += 1; if elems > 1_000_000 { return Err(INVALID.into()); }
                let ln = e.local_name(); let name = ln.as_ref();
                if depth == 0 { pfx = Some(package::root_x_prefix(e, b"worksheet").ok_or(INVALID)?); }
                let is_x = package::has_pfx(e, pfx.as_ref().unwrap().as_deref());
                if depth == 1 && is_x {
                    if name == b"sheetData" { sheet_data += 1; if sheet_data > 1 { return Err(INVALID.into()); } in_sd = !empty; }
                    else if name == b"dimension" && target.is_some() { dim = Some(range(&attr_val(e, b"ref")?.ok_or(INVALID)?)?); }
                }
                match name {
                    b"sheetProtection" | b"protectedRanges" => return Err("工作表受保护，请在 WPS 或 Excel 中取消保护后重试".into()),
                    b"AlternateContent" | b"tableParts" | b"pivotTableParts" | b"dynamicArrayProperties" | b"scenarios" => return Err("此工作表含兼容分支或特殊数据区域，请在 WPS 或 Excel 中编辑".into()),
                    b"mergeCell" => check_rect(&attr_val(e, b"ref")?.ok_or(INVALID)?, target, None, "不可编辑合并单元格（含左上角），请在 WPS 或 Excel 中编辑")?,
                    b"hyperlink" => check_rect(&attr_val(e, b"ref")?.ok_or(INVALID)?, target, None, "带超链接的单元格仅支持预览")?,
                    b"dataValidation" => {
                        in_dv = !empty; dv_sqref = false;
                        if let Some(refs) = attr_val(e, b"sqref")? { dv_sqref = true; for p in refs.split_ascii_whitespace() { check_rect(p, target, None, "带数据验证的单元格仅支持预览")?; } }
                        else if empty { return Err(INVALID.into()); }
                    }
                    b"sqref" if in_dv && !empty => { in_sqref = true; dv_buf.clear(); }
                    b"f" if is_x => {
                        if in_tcell { return Err(FORMULA.into()); }
                        if let Some(rf) = attr_val(e, b"ref")? { check_rect(&rf, target, None, FORMULA)?; }
                        else { let t = attr_val(e, b"t")?; if matches!(t.as_deref(), Some("array" | "dataTable")) { return Err(FORMULA.into()); } if t.as_deref() == Some("shared") && !empty { in_sf = true; sf_txt = false; } }
                    }
                    _ => {}
                }
                if let (Some(at), true) = (target, in_sd) {
                    if depth == 2 {
                        if !(is_x && name == b"row") { return Err(INVALID.into()); }
                        let rn: u32 = attr_val(e, b"r")?.and_then(|v| v.parse().ok()).ok_or(INVALID)?;
                        if rn <= prev_row || rn > 1_048_576 { return Err(INVALID.into()); }
                        prev_row = rn; cur_row = rn;
                        if rn == at.0 { found_row = true; in_trow = !empty; trow_ext = false; trow_last = 0; trow_spans = attr_val(e, b"spans")?.map(Cow::into_owned); }
                    } else if depth == 3 && (in_trow || dim.is_none()) {
                        if in_trow {
                            if is_x && name == b"extLst" && !trow_ext { trow_ext = true; }
                            else if !is_x || name != b"c" || trow_ext { return Err(INVALID.into()); }
                            else {
                                let (cr, cc) = address(&attr_val(e, b"r")?.ok_or(INVALID)?)?;
                                if cr != cur_row || cc <= trow_last { return Err(INVALID.into()); } trow_last = cc;
                                if dim.is_none() { u_lo = (u_lo.0.min(cr), u_lo.1.min(cc)); u_hi = (u_hi.0.max(cr), u_hi.1.max(cc)); }
                                if cc == at.1 {
                                    let mut ty = "n".to_string();
                                    for a in e.attributes() {
                                        let a = a.map_err(|_| INVALID)?; let k = a.key.as_ref();
                                        if k == b"xmlns" || k.starts_with(b"xmlns:") { continue; }
                                        if !matches!(k, b"r" | b"s" | b"t") { return Err(SPECIAL.into()); }
                                        if k == b"t" { ty = a.unescape_value().map_err(|_| INVALID)?.into_owned(); }
                                        if k == b"s" { let _: usize = a.unescape_value().map_err(|_| INVALID)?.parse().map_err(|_| INVALID)?; }
                                    }
                                    if empty { found_cell = Some(match ty.as_str() { "inlineStr" | "n" => Old::Blank, "s" => return Err(INVALID.into()), _ => return Err(SPECIAL.into()) }); }
                                    else { in_tcell = true; t_ty = ty; t_kids = 0; t_vtag = 0; t_buf.clear(); }
                                }
                            }
                        } else if is_x && name == b"c" && dim.is_none() {
                            let (cr, cc) = address(&attr_val(e, b"r")?.ok_or(INVALID)?)?; if cr != cur_row { return Err(INVALID.into()); }
                            u_lo = (u_lo.0.min(cr), u_lo.1.min(cc)); u_hi = (u_hi.0.max(cr), u_hi.1.max(cc));
                        }
                    } else if in_tcell {
                        let extra_attr = || e.attributes().any(|a| a.is_ok_and(|a| a.key.as_ref() != b"xmlns" && !a.key.as_ref().starts_with(b"xmlns:")));
                        if depth == 4 {
                            t_kids += 1; if t_kids > 1 || extra_attr() { return Err(SPECIAL.into()); }
                            if is_x && name == b"v" && matches!(t_ty.as_str(), "n" | "s") { if !empty { t_vtag = 1; } }
                            else if is_x && name == b"is" && t_ty == "inlineStr" { if !empty { t_vtag = 2; } } else { return Err(SPECIAL.into()); }
                        } else if depth == 5 && t_vtag == 2 && is_x && name == b"t" && t_kids <= 2 {
                            t_kids = 3;
                            for a in e.attributes() { let k = a.map_err(|_| INVALID)?.key; if k.as_ref() != b"xml:space" && k.as_ref() != b"xmlns" && !k.as_ref().starts_with(b"xmlns:") { return Err(SPECIAL.into()); } }
                            if !empty { t_vtag = 3; }
                        } else { return Err(SPECIAL.into()); }
                    }
                }
                if !empty { depth += 1; }
            }
            Event::End(ref e) => {
                depth = depth.saturating_sub(1); let ln = e.local_name(); let name = ln.as_ref();
                if in_sqref && name == b"sqref" { in_sqref = false; dv_sqref = true; for p in dv_buf.split_ascii_whitespace() { check_rect(p, target, None, "带数据验证的单元格仅支持预览")?; } }
                else if in_dv && name == b"dataValidation" { if !dv_sqref { return Err(INVALID.into()); } in_dv = false; }
                else if in_sf && name == b"f" { if sf_txt { return Err(FORMULA.into()); } in_sf = false; }
                if target.is_some() {
                    if in_tcell && depth == 3 {
                        in_tcell = false;
                        found_cell = Some(match t_ty.as_str() {
                            "inlineStr" => if t_kids == 0 { Old::Blank } else { Old::Text(decoded(std::mem::take(&mut t_buf))?) },
                            "s" => Old::Shared(t_buf.parse().map_err(|_| INVALID)?),
                            "n" => if t_buf.is_empty() { Old::Blank } else if t_buf.parse::<f64>().is_ok_and(f64::is_finite) { Old::Text(std::mem::take(&mut t_buf)) } else { return Err(SPECIAL.into()); },
                            _ => return Err(SPECIAL.into()),
                        });
                    } else if in_tcell && depth == 4 { t_vtag = if t_vtag == 3 { 2 } else { 0 }; }
                    if in_trow && depth == 2 { in_trow = false; } if in_sd && depth == 1 { in_sd = false; }
                }
            }
            Event::Text(ref t) if in_sqref || in_sf || in_tcell => {
                let txt = t.unescape().map_err(|_| INVALID)?;
                if in_sqref { dv_buf.push_str(&txt); } if in_sf && !txt.is_empty() { sf_txt = true; }
                if in_tcell { if matches!(t_vtag, 1 | 3) { t_buf.push_str(&txt); } else if !txt.trim().is_empty() { return Err(SPECIAL.into()); } }
            }
            Event::CData(ref t) if in_sqref || in_sf || in_tcell => {
                let txt = std::str::from_utf8(t).map_err(|_| INVALID)?;
                if in_sqref { dv_buf.push_str(txt); } if in_sf && !txt.is_empty() { sf_txt = true; }
                if in_tcell { if matches!(t_vtag, 1 | 3) { t_buf.push_str(txt); } else if !txt.trim().is_empty() { return Err(SPECIAL.into()); } }
            }
            Event::Comment(_) | Event::PI(_) if in_tcell => return Err(SPECIAL.into()),
            Event::Eof => break, _ => {}
        }
    }
    if sheet_data != 1 { return Err(INVALID.into()); }
    let Some(at) = target else { return Ok(None); };
    if !found_row { return Err(BLANK.into()); }
    match found_cell {
        Some(Old::Text(t)) => Ok(Some(t)), Some(Old::Shared(i)) => Ok(Some(shared(i)?)), Some(Old::Blank) => Ok(Some(String::new())), Some(Old::Number(n)) => Ok(Some(n.into())),
        None => {
            let bounds = match dim { Some(b) => b, None if u_hi.0 > 0 => (u_lo, u_hi), None => return Err(BLANK.into()) };
            if !inside(bounds, at) { return Err(BLANK.into()); }
            if let Some(spans) = trow_spans { let (lo, hi) = spans.split_once(':').ok_or(INVALID)?; if !(lo.parse::<u32>().map_err(|_| INVALID)?..=hi.parse::<u32>().map_err(|_| INVALID)?).contains(&at.1) { return Err(INVALID.into()); } }
            Ok(Some(String::new()))
        }
    }
}

fn markup(n: Node) -> bool { n.children().any(|c| !c.is_element() && !(c.is_text() && c.text().unwrap_or("").trim().is_empty())) }
fn escape_at(s: &[u8]) -> bool { s.len() >= 7 && s[0] == b'_' && s[1] == b'x' && s[6] == b'_' && s[2..6].iter().all(u8::is_ascii_hexdigit) }
pub(super) fn decoded(text: String) -> Res<String> {
    if !text.as_bytes().windows(7).any(escape_at) { valid_text(&text)?; return Ok(text); }
    let (mut units, mut s) = (Vec::with_capacity(text.len().min(32767)), text.as_str());
    while !s.is_empty() {
        if escape_at(s.as_bytes()) { units.push(u16::from_str_radix(&s[2..6], 16).map_err(|_| SPECIAL)?); s = &s[7..]; }
        else { let ch = s.chars().next().unwrap(); let mut b = [0; 2]; units.extend_from_slice(ch.encode_utf16(&mut b)); s = &s[ch.len_utf8()..]; }
        if units.len() > 32767 { return Err(SPECIAL.into()); }
    }
    let text = String::from_utf16(&units).map_err(|_| SPECIAL)?; valid_text(&text)?; Ok(text)
}
pub(super) fn plain_string(n: Node) -> Res<String> {
    if n.attributes().len() != 0 || markup(n) { return Err(SPECIAL.into()); }
    let mut el = children(n); let Some(t) = el.next() else { return Ok(String::new()); };
    if !is(t, "t") || el.next().is_some() || t.children().any(|c| !c.is_text()) || t.attributes().any(|a| a.namespace() != Some("http://www.w3.org/XML/1998/namespace") || a.name() != "space") { return Err(SPECIAL.into()); }
    decoded(t.children().filter_map(|c| c.text()).collect())
}
pub(super) fn valid_text(s: &str) -> Res<()> {
    if s.encode_utf16().count() > 32767 { return Err("单元格文本不能超过 32767 个 UTF-16 单元".into()); }
    if !valid_chars(s) { return Err("单元格含不支持的控制字符，请移除后重试".into()); } Ok(())
}
pub(super) fn ordinary(s: &str) -> bool {
    let unsigned = s.strip_prefix(['+', '-']).unwrap_or(s);
    let (mant, exp) = unsigned.split_once(['e', 'E']).map_or((unsigned, None), |(m, e)| (m, Some(e)));
    if let Some(e) = exp { let d = e.strip_prefix(['+', '-']).unwrap_or(e); if d.is_empty() || !d.bytes().all(|b| b.is_ascii_digit()) { return false; } }
    let (int, frac) = mant.split_once('.').unwrap_or((mant, ""));
    if int.is_empty() && frac.is_empty() || int.starts_with('0') && int.len() > 1 || !int.bytes().chain(frac.bytes()).all(|b| b.is_ascii_digit()) { return false; }
    let sig = int.bytes().chain(frac.bytes()).skip_while(|&b| b == b'0').count();
    sig <= 15 && s.parse::<f64>().is_ok_and(|n| (n == 0.0 && sig == 0) || n.is_normal() && n.abs() <= 9.99999999999999e307)
}
pub(super) fn text_xml(s: &str, out: &mut String) {
    let mut rest = s;
    while !rest.is_empty() {
        let c = rest.chars().next().unwrap();
        match c { '&' => out.push_str("&amp;"), '<' => out.push_str("&lt;"), '>' => out.push_str("&gt;"), '\r' => out.push_str("&#13;"), '_' if escape_at(rest.as_bytes()) => out.push_str("_x005F_"), _ => out.push(c) }
        rest = &rest[c.len_utf8()..];
    }
}

enum Old<'a> { Text(String), Number(&'a str), Shared(usize), Blank }
fn old<'a>(n: Node<'a, '_>) -> Res<Old<'a>> {
    if children(n).any(|f| is(f, "f")) { return Err(FORMULA.into()); }
    if markup(n) || n.attributes().any(|a| a.namespace().is_some() || !matches!(a.name(), "r"|"s"|"t")) { return Err(SPECIAL.into()); }
    let mut el = children(n); let val = el.next(); if el.next().is_some() { return Err(SPECIAL.into()); }
    let ty = n.attribute("t").unwrap_or("n");
    if ty == "inlineStr" { return match val { Some(v) if is(v, "is") => Ok(Old::Text(plain_string(v)?)), None => Ok(Old::Blank), _ => Err(SPECIAL.into()) }; }
    if !matches!(ty, "n" | "s") { return Err(SPECIAL.into()); }
    let value = match val { Some(v) if is(v, "v") && v.attributes().len() == 0 && v.children().all(|c| c.is_text()) && v.children().count() <= 1 => v.text().unwrap_or(""), None => "", _ => return Err(SPECIAL.into()) };
    if ty == "s" { return Ok(Old::Shared(value.parse().map_err(|_| INVALID)?)); }
    if value.is_empty() { return Ok(Old::Blank); }
    if !value.parse::<f64>().is_ok_and(f64::is_finite) { Err(SPECIAL.into()) } else { Ok(Old::Number(value)) }
}

#[derive(Clone, Copy)] enum Location<'a, 'i> { Existing(Node<'a, 'i>), Gap { row: Node<'a, 'i>, pos: usize, closed: bool } }
fn rendered(s: &str, loc: Location, at: Coord, text: &str, numeric: bool) -> String {
    let mut out = String::new();
    let p = match loc {
        Location::Existing(n) => {
            let (start, end) = (n.range().start, insertion(s, n));
            if let Some(a) = n.attribute_node("t") { let r = a.range(); out.push_str(&s[start..r.start]); out.push_str(&s[r.end..end]); } else { out.push_str(&s[start..end]); }
            prefix(s, n)
        }
        Location::Gap { row, .. } => { let p = prefix(s, row); let _ = write!(out, "<{p}c r=\"{}\"", reference(at)); p }
    };
    if text.is_empty() { out.push_str("/>"); } else if numeric { let _ = write!(out, "><{p}v>{text}</{p}v></{p}c>"); }
    else { let _ = write!(out, " t=\"inlineStr\"><{p}is><{p}t xml:space=\"preserve\">"); text_xml(text, &mut out); let _ = write!(out, "</{p}t></{p}is></{p}c>"); }
    out
}
fn style_id(s: &str) -> Res<usize> { s.parse().map_err(|_| INVALID.into()) }

pub(super) fn plan(s: &str, inputs: &Inputs, styles: &[bool], shared: impl FnOnce(&HashSet<usize>) -> Res<HashMap<usize, String>>) -> Res<Plan> {
    let d = xml(s)?; let root = d.root_element(); if !is(root, "worksheet") { return Err(INVALID.into()); }
    restrictions(root, inputs)?; let data = only(root, "sheetData")?;
    let mut dimension = children(root).find(|n| is(*n, "dimension")).map(|n| range(n.attribute("ref").ok_or(INVALID)?)).transpose()?;
    let mut colstyles = Vec::new();
    for n in children(root).filter(|n| is(*n, "cols")).flat_map(children) {
        if let Some(style) = n.attribute("style") {
            let (lo, hi) = (n.attribute("min").and_then(|v| v.parse::<u32>().ok()).ok_or(INVALID)?, n.attribute("max").and_then(|v| v.parse::<u32>().ok()).ok_or(INVALID)?);
            colstyles.push((lo..=hi, style_id(style)?));
        }
    }
    let (mut items, mut ids, mut prev) = (Vec::with_capacity(inputs.len()), HashSet::new(), 0);
    for row in children(data) {
        if !is(row, "row") { return Err(INVALID.into()); }
        let r: u32 = row.attribute("r").and_then(|v| v.parse().ok()).ok_or(INVALID)?;
        if r <= prev || r > 1_048_576 { return Err(INVALID.into()); } prev = r;
        let mut wanted = inputs.range((r, 1)..=(r, 16_384)).peekable(); if wanted.peek().is_none() { continue; }
        let rowstyle = matches!(row.attribute("customFormat"), Some("1" | "true")).then(|| row.attribute("s").map(style_id).transpose()).transpose()?.flatten();
        let (mut cells, mut last, mut ext) = (Vec::new(), 0, false);
        for n in children(row) {
            if is(n, "extLst") && !ext { ext = true; continue; } if !is(n, "c") || ext { return Err(INVALID.into()); }
            let (cr, c) = address(n.attribute("r").ok_or(INVALID)?)?; if cr != r || c <= last { return Err(INVALID.into()); } last = c; cells.push((c, n));
        }
        for (&at, &requested) in wanted {
            let c = at.1;
            let (loc, value, style) = match cells.binary_search_by_key(&c, |(col, _)| *col) {
                Ok(i) => { let n = cells[i].1; (Location::Existing(n), old(n)?, n.attribute("s").map(style_id).transpose()?) }
                Err(i) => {
                    let bounds = match dimension { Some(b) => b, None => *dimension.insert(used_cells(data)?) };
                    if !inside(bounds, at) { return Err(BLANK.into()); }
                    if let Some(spans) = row.attribute("spans") { let (lo, hi) = spans.split_once(':').ok_or(INVALID)?; if !(lo.parse::<u32>().map_err(|_| INVALID)?..=hi.parse::<u32>().map_err(|_| INVALID)?).contains(&c) { return Err(INVALID.into()); } }
                    let end = open_end(s, row); let closed = s.as_bytes()[end - 1] == b'/';
                    let pos = if closed { end - 1 } else { cells.get(i).map(|(_, n)| n.range().start).or_else(|| cells.last().map(|(_, n)| n.range().end)).unwrap_or(end + 1) };
                    (Location::Gap { row, pos, closed }, Old::Blank, None)
                }
            };
            if let Old::Shared(i) = value { ids.insert(i); }
            let style = style.or(rowstyle).or_else(|| colstyles.iter().rev().find(|(sp, _)| sp.contains(&c)).map(|v| v.1)).unwrap_or(0);
            items.push((at, requested, loc, value, *styles.get(style).ok_or(INVALID)?));
        }
    }
    if items.len() != inputs.len() { return Err(BLANK.into()); }
    let strings = if ids.is_empty() { HashMap::new() } else { shared(&ids)? };
    let (mut plan, mut empty_rows) = (Plan { patches: Vec::new(), inspected: None, changed_shared: false }, BTreeMap::<usize, (&str, String)>::new());
    for (at, requested, loc, value, force_text) in items {
        let (is_text, was_shared, blank) = (matches!(value, Old::Text(_) | Old::Shared(_)), matches!(value, Old::Shared(_)), matches!(value, Old::Blank));
        let raw = match value { Old::Text(t) => Cow::Owned(t), Old::Shared(i) => Cow::Borrowed(strings.get(&i).ok_or(INVALID)?.as_str()), Old::Number(n) => Cow::Borrowed(n), Old::Blank => Cow::Borrowed("") };
        let Some(text) = requested else { plan.inspected = Some(raw.into_owned()); continue; };
        if text == raw && (!text.is_empty() || blank) { continue; }
        let cell = rendered(s, loc, at, text, !is_text && !force_text && ordinary(text));
        match loc {
            Location::Existing(n) => plan.patches.push((n.range(), cell)),
            Location::Gap { row, pos, closed: true } => empty_rows.entry(pos).or_insert_with(|| (prefix(s, row), String::new())).1.push_str(&cell),
            Location::Gap { pos, .. } => plan.patches.push((pos..pos, cell)),
        }
        plan.changed_shared |= was_shared;
    }
    for (pos, (p, cells)) in empty_rows { plan.patches.push((pos..pos + 2, format!(">{cells}</{p}row>"))); }
    Ok(plan)
}
