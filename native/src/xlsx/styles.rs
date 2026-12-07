//! `xl/styles.xml`: fonts, fills, borders, number formats and cell formats (`cellXfs`).

use super::numfmt::{self, Format};
use crate::{color::{self, Rgb, Theme}, css::{self, push_class, Border, Line}, xml::{self, child, elems, is}};
use std::collections::HashMap;

pub struct ColorCtx<'a> { pub theme: &'a Theme, pub indexed: &'a [Rgb] }

pub fn color_of(get: &dyn Fn(&str) -> Option<String>, ctx: &ColorCtx) -> Option<Rgb> {
    let base = if let Some(rgb) = get("rgb") { Rgb::hex(&rgb) }
        else if let Some(t) = get("theme") { t.trim().parse::<usize>().ok().and_then(|i| ctx.theme.excel(i)) }
        else if let Some(i) = get("indexed") { i.trim().parse::<usize>().ok().and_then(|i| color::indexed(i, ctx.indexed)) }
        else { None }?;
    Some(match get("tint").and_then(|t| t.trim().parse::<f64>().ok()) { Some(t) if t != 0.0 => base.tint(t), _ => base })
}
fn on(v: Option<String>) -> bool { !matches!(v.as_deref(), Some("0" | "false" | "off")) }

#[derive(Clone, Default, Debug)]
pub struct Font { pub bold: bool, pub italic: bool, pub strike: bool, pub underline: u8, pub size: Option<f64>, pub color: Option<Rgb>, pub name: Option<String>, pub vert: u8 }

impl Font {
    pub fn apply(&mut self, tag: &str, get: &dyn Fn(&str) -> Option<String>, ctx: &ColorCtx) {
        match tag {
            "b" => self.bold = on(get("val")), "i" => self.italic = on(get("val")), "strike" => self.strike = on(get("val")),
            "u" => self.underline = match get("val").as_deref() { None | Some("single" | "singleAccounting") => 1, Some("double" | "doubleAccounting") => 2, _ => 0 },
            "sz" => self.size = get("val").and_then(|v| v.trim().parse().ok()),
            "color" => self.color = color_of(get, ctx),
            "name" | "rFont" => self.name = get("val"),
            "vertAlign" => self.vert = match get("val").as_deref() { Some("superscript") => 1, Some("subscript") => 2, _ => 0 },
            _ => {}
        }
    }
    fn size_class(&self) -> String { css::size(self.size.unwrap_or(11.0) * 2.0).unwrap_or_else(|| "f22".into()) }
    fn family_class(&self) -> Option<&'static str> { self.name.as_deref().and_then(css::font_class) }
    fn decoration(&self, out: &mut String) {
        let c = match (self.underline, self.strike) { (0, false) => return, (1, false) => "u", (2, _) => "uu", (0, true) => "s", _ => "us" };
        push_class(out, c);
    }
    pub fn run_class(&self) -> String {
        let mut s = String::new();
        push_class(&mut s, if self.bold { "b" } else { "nb" });
        if self.italic { push_class(&mut s, "i"); }
        self.decoration(&mut s);
        if self.size.is_some() { push_class(&mut s, &self.size_class()); }
        if let Some(f) = self.family_class() { push_class(&mut s, &f); }
        if let Some(c) = self.color { css::fg_to(&mut s, c); }
        match self.vert { 1 => push_class(&mut s, "sup"), 2 => push_class(&mut s, "sub"), _ => {} }
        s
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum HAlign { General, Left, Center, Right, Justify }
pub const LEFT: usize = 0; pub const RIGHT: usize = 1; pub const TOP: usize = 2; pub const BOTTOM: usize = 3;

#[derive(Clone, Debug)]
pub struct Xf {
    pub class: String, pub fg: Option<String>, pub fmt: usize, pub halign: HAlign, pub wrap: bool, pub fill: bool,
    pub borders: [Option<Border>; 4], pub any_border: bool, pub ind_left: Option<String>, pub ind_right: Option<String>, pub font_px: f64,
}
impl Xf {
    fn plain() -> Xf { Xf { class: String::new(), fg: None, fmt: 0, halign: HAlign::General, wrap: false, fill: false, borders: [None; 4], any_border: false, ind_left: None, ind_right: None, font_px: 14.67 } }
    pub fn visible(&self) -> bool { self.fill || self.any_border }
}

pub struct Styles { pub xfs: Vec<Xf>, pub formats: Vec<Format>, pub table_class: String, pub indexed: Vec<Rgb> }
impl Default for Styles { fn default() -> Self { Styles { xfs: vec![Xf::plain()], formats: vec![Format::general()], table_class: String::new(), indexed: Vec::new() } } }

impl Styles {
    pub(super) fn add_number_format(&mut self, code: &str) -> u16 { self.xfs.push(Xf { fmt: self.formats.len(), ..Xf::plain() }); self.formats.push(numfmt::parse(code)); (self.xfs.len() - 1) as u16 }
    pub fn xf(&self, i: usize) -> &Xf { self.xfs.get(i).unwrap_or(&self.xfs[0]) }

    pub fn parse(xml_text: Option<&str>, theme: &Theme) -> Styles {
        let mut st = Styles::default();
        let Some(doc) = xml_text.and_then(|t| roxmltree::Document::parse_with_options(t, xml::OPTS).ok()) else { return st };
        let root = doc.root_element();
        if let Some(ic) = child(root, "x", "colors").and_then(|c| child(c, "x", "indexedColors")) {
            st.indexed = elems(ic).filter_map(|n| n.attribute("rgb").and_then(Rgb::hex)).collect();
        }
        let ctx = ColorCtx { theme, indexed: &st.indexed };
        let mut custom = HashMap::new();
        if let Some(nf) = child(root, "x", "numFmts") {
            for n in elems(nf).filter(|n| is(*n, "x", "numFmt")) {
                if let (Some(id), Some(code)) = (xml::num::<u32>(n.attribute("numFmtId")), n.attribute("formatCode")) { custom.insert(id, code.to_string()); }
            }
        }
        let mut fonts = Vec::new();
        if let Some(fs) = child(root, "x", "fonts") {
            for f in elems(fs).filter(|n| is(*n, "x", "font")) {
                let mut font = Font::default();
                for p in elems(f) { font.apply(p.tag_name().name(), &|k| p.attribute(k).map(String::from), &ctx); }
                fonts.push(font);
            }
        }
        let fills: Vec<Option<Rgb>> = child(root, "x", "fills").map(|fs| elems(fs).filter(|n| is(*n, "x", "fill")).map(|f| fill_color(f, &ctx)).collect()).unwrap_or_default();
        let borders: Vec<[Option<Border>; 4]> = child(root, "x", "borders").map(|bs| elems(bs).filter(|n| is(*n, "x", "border")).map(|b| {
            let side = |ns: [&str; 2]| elems(b).find(|n| ns.contains(&n.tag_name().name())).and_then(|n| border_of(n, &ctx));
            [side(["left", "start"]), side(["right", "end"]), side(["top", "top"]), side(["bottom", "bottom"])]
        }).collect()).unwrap_or_default();

        let default_font = fonts.first().cloned().unwrap_or_default();
        let (def_size, def_family) = (default_font.size_class(), default_font.family_class());
        if def_size != "f22" { push_class(&mut st.table_class, &def_size); }
        if let Some(f) = &def_family { push_class(&mut st.table_class, f); }

        let mut by_code = HashMap::from([("General".to_string(), 0usize)]);
        let Some(xfs) = child(root, "x", "cellXfs") else { return st };
        st.xfs.clear();
        for x in elems(xfs).filter(|n| is(*n, "x", "xf")).take(65_000) {
            let idx = |name: &str| xml::num::<usize>(x.attribute(name)).unwrap_or(0);
            let mut xf = Xf::plain();
            let id = xml::num::<u32>(x.attribute("numFmtId")).unwrap_or(0);
            let code = custom.get(&id).map(String::as_str).or_else(|| numfmt::builtin(id)).unwrap_or("General");
            xf.fmt = *by_code.entry(code.to_string()).or_insert_with(|| { st.formats.push(numfmt::parse(code)); st.formats.len() - 1 });
            let font = fonts.get(idx("fontId")).unwrap_or(&default_font);
            let mut class = String::new();
            if font.bold { push_class(&mut class, "b"); }
            if font.italic { push_class(&mut class, "i"); }
            font.decoration(&mut class);
            let sc = font.size_class(); if sc != def_size { push_class(&mut class, &sc); }
            let fam = font.family_class(); if fam != def_family { if let Some(f) = &fam { push_class(&mut class, f); } }
            match font.vert { 1 => push_class(&mut class, "sup"), 2 => push_class(&mut class, "sub"), _ => {} }
            xf.font_px = font.size.unwrap_or(11.0) * 4.0 / 3.0;
            xf.fg = font.color.filter(|&c| c != Rgb::BLACK).map(css::fg);
            if let Some(Some(c)) = fills.get(idx("fillId")) { push_class(&mut class, &css::bg(*c)); xf.fill = true; }
            if let Some(b) = borders.get(idx("borderId")) { xf.borders = *b; xf.any_border = b.iter().any(Option::is_some); }
            if let Some(al) = child(x, "x", "alignment") {
                xf.halign = match al.attribute("horizontal") { Some("left") => HAlign::Left, Some("center" | "centerContinuous") => HAlign::Center, Some("right") => HAlign::Right, Some("justify" | "distributed") => HAlign::Justify, _ => HAlign::General };
                match al.attribute("vertical") { Some("top") => push_class(&mut class, "vt"), Some("center") => push_class(&mut class, "vm"), _ => {} }
                if matches!(al.attribute("wrapText"), Some("1" | "true")) { xf.wrap = true; push_class(&mut class, "ww"); }
                match xf.halign { HAlign::Left => push_class(&mut class, "al"), HAlign::Center => push_class(&mut class, "ac"), HAlign::Right => push_class(&mut class, "ar"), HAlign::Justify => push_class(&mut class, "aj"), HAlign::General => {} }
                let indent = xml::num::<u32>(al.attribute("indent")).unwrap_or(0);
                if indent > 0 { xf.ind_left = css::indent_level(indent); xf.ind_right = css::pad_right(indent as f64 * 9.0 + 3.0); }
            }
            xf.class = class; st.xfs.push(xf);
        }
        if st.xfs.is_empty() { st.xfs.push(Xf::plain()); }
        st
    }
}

fn fill_color(f: roxmltree::Node<'_, '_>, ctx: &ColorCtx) -> Option<Rgb> {
    if let Some(p) = child(f, "x", "patternFill") {
        if matches!(p.attribute("patternType").unwrap_or("solid"), "none" | "gray125") { return None; }
        return child(p, "x", "fgColor").and_then(|c| color_of(&|k| c.attribute(k).map(String::from), ctx));
    }
    child(f, "x", "gradientFill").and_then(|g| child(g, "x", "stop")).and_then(|s| child(s, "x", "color")).and_then(|c| color_of(&|k| c.attribute(k).map(String::from), ctx))
}

fn border_of(n: roxmltree::Node<'_, '_>, ctx: &ColorCtx) -> Option<Border> {
    let line = match n.attribute("style")? {
        "none" => return None, "thin" | "hair" => Line::Thin, "medium" => Line::Medium, "thick" => Line::Thick,
        "double" => Line::Double, "dotted" => Line::Dotted,
        "dashed"|"dashDot"|"dashDotDot"|"mediumDashed"|"mediumDashDot"|"mediumDashDotDot"|"slantDashDot" => Line::Dashed, _ => Line::Thin,
    };
    Some(Border { line, color: child(n, "x", "color").and_then(|c| color_of(&|k| c.attribute(k).map(String::from), ctx)) })
}

#[cfg(test)]
mod tests {
    use super::*;
    const STYLES: &str = r#"<?xml version="1.0" encoding="UTF-8"?><styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
<numFmts count="1"><numFmt numFmtId="164" formatCode="0.0&quot;x&quot;"/></numFmts>
<fonts count="4"><font><sz val="11"/><color theme="1"/><name val="Calibri"/></font><font><b/><i/><u val="double"/><strike/><sz val="14"/><color rgb="FFFF0000"/><name val="宋体"/></font><font><sz val="10"/><color theme="4" tint="0.4"/><name val="Arial"/><u/></font><font><b val="0"/><sz val="11"/><color indexed="10"/><vertAlign val="superscript"/></font></fonts>
<fills count="4"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor rgb="FFFFFF00"/><bgColor indexed="64"/></patternFill></fill><fill><gradientFill degree="90"><stop position="0"><color rgb="FF00FF00"/></stop><stop position="1"><color rgb="FF0000FF"/></stop></gradientFill></fill></fills>
<borders count="3"><border><left/><right/><top/><bottom/><diagonal/></border><border><left style="thin"><color auto="1"/></left><right style="medium"><color rgb="FF808080"/></right><top style="dashed"/><bottom style="double"/></border><border><left style="hair"/><right style="mediumDashed"/><top style="thick"/><bottom style="dotted"/></border></borders>
<cellXfs count="5"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/><xf numFmtId="164" fontId="1" fillId="2" borderId="1" applyAlignment="1"><alignment horizontal="center" vertical="center" wrapText="1"/></xf><xf numFmtId="14" fontId="2" fillId="3" borderId="2"><alignment horizontal="left" indent="2" vertical="top"/></xf><xf numFmtId="9" fontId="3" fillId="0" borderId="0"/><xf numFmtId="164" fontId="0" fillId="1" borderId="0"/></cellXfs></styleSheet>"#;
    fn styles() -> Styles { Styles::parse(Some(STYLES), &Theme::default()) }
    #[test] fn formats_are_shared_and_resolved() {
        let s = styles(); assert!(s.xfs.len() == 5 && s.xfs[1].fmt == s.xfs[4].fmt && s.formats[s.xfs[0].fmt].is_general());
        let mut o = String::new(); s.formats[s.xfs[1].fmt].number(2.5, false, &mut o); assert_eq!(o, "2.5x");
        o.clear(); s.formats[s.xfs[2].fmt].number(45000.0, false, &mut o); assert_eq!(o, "2023/3/15");
    }
    #[test] fn font_fill_alignment_classes() {
        let s = styles(); let x = &s.xfs[1];
        assert!(x.class == "b i uu f28 ffsong k770 vm ww ac" && x.fg.as_deref() == Some("c700") && x.fill && x.wrap && x.any_border && x.halign == HAlign::Center && (x.font_px - 18.67).abs() < 0.01);
        assert!(s.xfs[0].class.is_empty() && s.xfs[0].fg.is_none() && !s.xfs[0].visible());
    }
    #[test] fn theme_tint_indexed_and_gradient() {
        let s = styles(); let (x, y) = (&s.xfs[2], &s.xfs[3]);
        assert!(x.class == "u f20 k070 vt al" && x.fg.as_deref() == Some(css::fg(Theme::default().excel(4).unwrap().tint(0.4)).as_str()) && x.ind_left.as_deref() == Some("xi2") && x.ind_right.is_some());
        assert!(y.class == "sup" && y.fg.as_deref() == Some("c700") && !s.xfs[4].fill);
    }
    #[test] fn border_mapping() {
        let s = styles(); let (b, c) = (s.xfs[1].borders, s.xfs[2].borders);
        assert_eq!(b, [Some(Border{line:Line::Thin,color:None}), Some(Border{line:Line::Medium,color:Some(Rgb(0x80,0x80,0x80))}), Some(Border{line:Line::Dashed,color:None}), Some(Border{line:Line::Double,color:None})]);
        assert!(c[LEFT].map(|b|b.line)==Some(Line::Thin) && c[RIGHT].map(|b|b.line)==Some(Line::Dashed) && c[TOP].map(|b|b.line)==Some(Line::Thick) && c[BOTTOM].map(|b|b.line)==Some(Line::Dotted) && !s.xfs[0].any_border);
    }
    #[test] fn default_font_goes_on_the_table() {
        let s = Styles::parse(Some(r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts><font><sz val="10"/><name val="宋体"/></font><font><sz val="10"/><name val="宋体"/><b/></font><font><sz val="12"/><name val="Arial"/></font></fonts><fills><fill/></fills><borders><border/></borders><cellXfs><xf fontId="0"/><xf fontId="1"/><xf fontId="2"/></cellXfs></styleSheet>"#), &Theme::default());
        assert_eq!((s.table_class.as_str(), s.xfs[0].class.as_str(), s.xfs[1].class.as_str(), s.xfs[2].class.as_str()), ("f20 ffsong", "", "b", "f24 ffh"));
    }
    #[test] fn custom_indexed_palette() {
        let s = Styles::parse(Some(r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><colors><indexedColors><rgbColor rgb="FF000000"/><rgbColor rgb="FFFFFFFF"/><rgbColor rgb="FF123456"/></indexedColors></colors><fonts><font><color indexed="2"/></font></fonts><fills><fill/></fills><borders><border/></borders><cellXfs><xf fontId="0"/></cellXfs></styleSheet>"#), &Theme::default());
        assert_eq!(s.xfs[0].fg.as_deref(), Some(css::fg(Rgb(0x12, 0x34, 0x56)).as_str()));
    }
    #[test] fn missing_styles_still_work() { let s = Styles::parse(None, &Theme::default()); assert!(s.xfs.len() == 1 && s.xf(99).class.is_empty()); }
}
