//! `xl/sharedStrings.xml` and inline strings: plain text plus rich-text runs.

use super::{eligibility::{Reason, EDIT_XML_LIMIT}, styles::{ColorCtx, Font}};
use quick_xml::{events::{BytesStart, Event}, Reader};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)] pub struct Run { pub text: String, pub class: String }
#[derive(Default, Debug)] pub struct Si { pub text: String, pub runs: Vec<Run>, pub(super) reason: Reason }
#[derive(Default)] pub struct Strings { text: String, spans: Vec<(u32, u32)>, rich: HashMap<u32, Vec<Run>>, reasons: Vec<Reason> }

impl Strings {
    #[cfg(test)] pub fn len(&self) -> usize { self.spans.len() }
    pub fn get(&self, i: u32) -> Option<&str> { let (s, l) = *self.spans.get(i as usize)?; self.text.get(s as usize..(s + l) as usize) }
    pub fn rich(&self, i: u32) -> Option<&[Run]> { self.rich.get(&i).map(Vec::as_slice) }
    pub(super) fn reason(&self, i: u32) -> Reason { self.reasons.get(i as usize).copied().unwrap_or(Reason::Special) }

    pub fn parse(bytes: &[u8], ctx: &ColorCtx) -> Strings {
        let (mut st, editable, mut r) = (Strings::default(), bytes.len() <= EDIT_XML_LIMIT, Reader::from_reader(bytes));
        loop {
            match r.read_event() {
                Ok(Event::Start(e)) if e.local_name().as_ref() == b"si" => {
                    let si = read_si(&mut r, ctx, b"si");
                    let (start, idx) = (st.text.len() as u32, st.spans.len() as u32);
                    st.text.push_str(&si.text); st.spans.push((start, si.text.len() as u32));
                    if editable { st.reasons.push(if has_attrs(&e) { Reason::Special } else { si.reason }); }
                    if !si.runs.is_empty() { st.rich.insert(idx, si.runs); }
                }
                Ok(Event::Empty(e)) if e.local_name().as_ref() == b"si" => {
                    st.spans.push((st.text.len() as u32, 0));
                    if editable { st.reasons.push(if has_attrs(&e) { Reason::Special } else { Reason::None }); }
                }
                Ok(Event::Eof) | Err(_) => break,
                _ => {}
            }
        }
        st
    }
}

fn apply_font(font: &mut Font, e: &BytesStart, ctx: &ColorCtx) {
    let local = e.local_name();
    let tag = std::str::from_utf8(local.as_ref()).unwrap_or("");
    font.apply(tag, &|k| {
        let kb = k.as_bytes();
        e.attributes().with_checks(false).flatten().find(|a| a.key.local_name().as_ref() == kb)
            .and_then(|a| a.unescape_value().ok().map(|v| v.into_owned()))
    }, ctx);
}

pub(super) fn has_attrs(e: &BytesStart) -> bool {
    e.attributes().flatten().any(|a| a.key.as_ref() != b"xmlns" && !a.key.as_ref().starts_with(b"xmlns:"))
}

pub fn read_si(r: &mut Reader<&[u8]>, ctx: &ColorCtx, end: &[u8]) -> Si {
    let (mut si, mut in_t, mut in_run, mut in_rpr, mut has_rpr, mut seen_text) = (Si::default(), false, false, false, false, false);
    let (mut font, mut run) = (Font::default(), String::new());
    loop {
        let ev = r.read_event();
        let empty = matches!(&ev, Ok(Event::Empty(_)));
        match ev {
            Ok(Event::Start(e) | Event::Empty(e)) => {
                match e.local_name().as_ref() {
                    b"t" if !seen_text && !in_run => {
                        seen_text = true;
                        if e.attributes().flatten().any(|a| !matches!(a.key.as_ref(), b"xml:space" | b"xmlns") && !a.key.as_ref().starts_with(b"xmlns:")) { si.reason = Reason::Special; }
                    }
                    b"r" | b"rPh" => si.reason = Reason::Rich,
                    _ if si.reason == Reason::None => si.reason = Reason::Special, _ => {}
                }
                if empty { if in_rpr { apply_font(&mut font, &e, ctx); } continue; }
                match e.local_name().as_ref() {
                    b"t" => in_t = true,
                    b"r" => { in_run = true; has_rpr = false; run.clear(); }
                    b"rPr" => { in_rpr = true; has_rpr = true; font = Font::default(); }
                    b"rPh" => { let _ = r.read_to_end(e.name()); }
                    _ if in_rpr => apply_font(&mut font, &e, ctx), _ => {}
                }
            }
            Ok(Event::Text(t)) if in_t => {
                let s = t.unescape().map_or_else(|_| String::from_utf8_lossy(&t).into_owned(), |c| c.into_owned());
                si.text.push_str(&s); if in_run { run.push_str(&s); }
            }
            Ok(Event::CData(t)) if in_t => { let s = String::from_utf8_lossy(&t); si.text.push_str(&s); if in_run { run.push_str(&s); } }
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                b"t" => in_t = false, b"rPr" => in_rpr = false,
                b"r" => { in_run = false; si.runs.push(Run { text: unescape_x(std::mem::take(&mut run)), class: if has_rpr { font.run_class() } else { String::new() } }); }
                n if n == end => break, _ => {}
            },
            Ok(Event::Comment(_) | Event::PI(_)) => si.reason = Reason::Special,
            Ok(Event::Text(t)) if !t.iter().all(u8::is_ascii_whitespace) => si.reason = Reason::Special,
            Ok(Event::Eof) | Err(_) => break, _ => {}
        }
    }
    let mut invalid = false;
    si.text = decode_x(si.text, &mut invalid);
    if invalid || si.text.len() > 32767 && si.text.encode_utf16().count() > 32767 { si.reason = Reason::Special; }
    if si.runs.iter().all(|r| r.class.is_empty()) { si.runs.clear(); } else { si.runs.retain(|r| !r.text.is_empty()); }
    si
}

pub fn unescape_x(s: String) -> String { decode_x(s, &mut false) }
fn escaped(s: &[u8]) -> Option<u16> {
    (s.len() >= 7 && s.starts_with(b"_x") && s[6] == b'_' && s[2..6].iter().all(u8::is_ascii_hexdigit))
        .then(|| u16::from_str_radix(std::str::from_utf8(&s[2..6]).ok()?, 16).ok()).flatten()
}
fn decode_x(s: String, invalid: &mut bool) -> String {
    if !s.contains("_x") { return s; }
    let (b, mut out, mut i, mut last) = (s.as_bytes(), String::with_capacity(s.len()), 0, 0);
    while i < b.len() {
        if let Some(unit) = escaped(&b[i..]) {
            let mut end = i + 7;
            let cp = if (0xd800..=0xdbff).contains(&unit) {
                escaped(&b[end..]).filter(|u| (0xdc00..=0xdfff).contains(u)).map(|lo| { end += 7; 0x10000 + ((u32::from(unit) - 0xd800) << 10) + u32::from(lo) - 0xdc00 })
            } else { Some(u32::from(unit)) };
            if let Some(c) = cp.and_then(char::from_u32) {
                *invalid |= matches!(c, '\u{fffe}' | '\u{ffff}') || c < ' ' && !matches!(c, '\t' | '\r' | '\n');
                out.push_str(&s[last..i]); out.push(c); i = end; last = i; continue;
            }
            *invalid = true;
        }
        i += 1;
    }
    out.push_str(&s[last..]); out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::Theme;
    fn table(xml: &str) -> Strings { let t = Theme::default(); Strings::parse(xml.as_bytes(), &ColorCtx { theme: &t, indexed: &[] }) }
    #[test]
    fn plain_and_rich() {
        let s = table(r#"<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="3"><si><t>hello</t></si><si><r><rPr><b/><sz val="14"/><color rgb="FFFF0000"/><rFont val="Arial"/></rPr><t>Big</t></r><r><t xml:space="preserve"> plain &amp; more</t></r></si><si><t>a</t><rPh sb="0" eb="1"><t>ignored</t></rPh><phoneticPr fontId="1"/></si><si/></sst>"#);
        assert_eq!((s.len(), s.get(0), s.rich(0).is_none(), s.get(1), s.get(2), s.get(3), s.get(4)), (4, Some("hello"), true, Some("Big plain & more"), Some("a"), Some(""), None));
        assert_eq!(s.rich(1).unwrap(), &[Run { text: "Big".into(), class: "b f28 ffh c700".into() }, Run { text: " plain & more".into(), class: String::new() }]);
    }
    #[test]
    fn run_fonts() {
        let s = table(r#"<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><si><r><rPr><i/><u/><strike/><vertAlign val="superscript"/></rPr><t>x</t></r><r><rPr><u val="double"/></rPr><t>y</t></r></si></sst>"#);
        let r = s.rich(0).unwrap(); assert_eq!((r[0].class.as_str(), r[1].class.as_str()), ("nb i us sup", "nb uu"));
    }
    #[test]
    fn escapes() {
        for (a, b) in [("a_x000D__x000A_b", "a\r\nb"), ("_x4E2D_文", "中文"), ("snake_x_case", "snake_x_case"), ("plain", "plain")] { assert_eq!(unescape_x(a.into()), b); }
    }
}
