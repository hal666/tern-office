//! roxmltree helpers matching canonical OOXML namespace prefixes.

use roxmltree::{Node, ParsingOptions};

pub const OPTS: ParsingOptions = ParsingOptions { allow_dtd: true, nodes_limit: u32::MAX };

pub fn prefix(uri: Option<&str>) -> &'static str {
    match uri {
        None => "",
        Some("http://schemas.openxmlformats.org/wordprocessingml/2006/main" | "http://purl.oclc.org/ooxml/wordprocessingml/main") => "w",
        Some("http://schemas.openxmlformats.org/officeDocument/2006/relationships" | "http://purl.oclc.org/ooxml/officeDocument/relationships") => "r",
        Some("http://schemas.openxmlformats.org/drawingml/2006/main" | "http://purl.oclc.org/ooxml/drawingml/main") => "a",
        Some("http://schemas.openxmlformats.org/drawingml/2006/picture" | "http://purl.oclc.org/ooxml/drawingml/picture") => "pic",
        Some("http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" | "http://purl.oclc.org/ooxml/drawingml/wordprocessingDrawing") => "wp",
        Some("http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" | "http://purl.oclc.org/ooxml/drawingml/spreadsheetDrawing") => "xdr",
        Some("http://schemas.openxmlformats.org/drawingml/2006/chart" | "http://purl.oclc.org/ooxml/drawingml/chart") => "c",
        Some("http://schemas.openxmlformats.org/officeDocument/2006/math" | "http://purl.oclc.org/ooxml/officeDocument/math") => "m",
        Some("http://schemas.openxmlformats.org/spreadsheetml/2006/main" | "http://purl.oclc.org/ooxml/spreadsheetml/main") => "x",
        Some("http://schemas.openxmlformats.org/markup-compatibility/2006") => "mc",
        Some("urn:schemas-microsoft-com:vml") => "v",
        Some("urn:schemas-microsoft-com:office:office") => "o",
        Some("http://schemas.microsoft.com/office/word/2010/wordprocessingShape") => "wps",
        Some("http://schemas.microsoft.com/office/word/2010/wordprocessingGroup") => "wpg",
        Some("http://schemas.microsoft.com/office/word/2010/wordml") => "w14",
        Some("http://www.w3.org/XML/1998/namespace") => "xml",
        Some("http://schemas.openxmlformats.org/package/2006/relationships") => "pr",
        _ => "?",
    }
}

#[inline]
pub fn tag<'a>(n: Node<'a, '_>) -> (&'static str, &'a str) {
    let t = n.tag_name();
    (prefix(t.namespace()), t.name())
}

#[inline]
pub fn is(n: Node, pfx: &str, name: &str) -> bool {
    n.is_element() && n.tag_name().name() == name && prefix(n.tag_name().namespace()) == pfx
}

pub fn child<'a, 'i>(n: Node<'a, 'i>, pfx: &str, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| is(*c, pfx, name))
}
pub fn children<'a, 'i: 'a>(n: Node<'a, 'i>, pfx: &'a str, name: &'a str) -> impl Iterator<Item = Node<'a, 'i>> + 'a {
    n.children().filter(move |c| is(*c, pfx, name))
}
pub fn elems<'a, 'i: 'a>(n: Node<'a, 'i>) -> impl Iterator<Item = Node<'a, 'i>> + 'a {
    n.children().filter(|c| c.is_element())
}
pub fn attr<'a>(n: Node<'a, '_>, pfx: &str, name: &str) -> Option<&'a str> {
    n.attributes().find(|a| a.name() == name && prefix(a.namespace()) == pfx).map(|a| a.value())
}
pub fn wval<'a>(n: Node<'a, '_>) -> Option<&'a str> { attr(n, "w", "val") }
pub fn child_wval<'a>(n: Node<'a, '_>, name: &str) -> Option<&'a str> { child(n, "w", name).and_then(wval) }
pub fn on_off(v: Option<&str>) -> bool { !matches!(v, Some("0" | "false" | "off" | "none")) }

pub fn push_text(n: Node, out: &mut String) {
    for d in n.descendants() {
        if d.is_text() { out.push_str(d.text().unwrap_or("")); }
    }
}

pub fn text(n: Node) -> String {
    let mut s = String::new();
    push_text(n, &mut s);
    s
}

pub fn num<T: std::str::FromStr>(v: Option<&str>) -> Option<T> { v.and_then(|s| s.trim().parse().ok()) }

pub fn twips(v: Option<&str>) -> Option<f64> {
    let s = v?.trim();
    let (n, unit) = s.split_at(s.find(|c: char| c.is_ascii_alphabetic() || c == '%').unwrap_or(s.len()));
    let n: f64 = n.parse().ok()?;
    Some(match unit {
        "" => n, "pt" => n * 20.0, "in" => n * 1440.0, "cm" => n * 1440.0 / 2.54,
        "mm" => n * 144.0 / 2.54, "pc" | "pi" => n * 240.0, _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matches_strict_and_transitional() {
        for src in [
            r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body/></w:document>"#,
            r#"<q:document xmlns:q="http://purl.oclc.org/ooxml/wordprocessingml/main"><q:body/></q:document>"#,
        ] {
            let d = roxmltree::Document::parse(src).unwrap();
            assert!(is(d.root_element(), "w", "document") && child(d.root_element(), "w", "body").is_some());
        }
    }
    #[test]
    fn twips_units() {
        assert_eq!((twips(Some("720")), twips(Some("1in")), twips(Some("12pt"))), (Some(720.0), Some(1440.0), Some(240.0)));
    }
}
