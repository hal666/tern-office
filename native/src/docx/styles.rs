//! `styles.xml`: docDefaults, style inheritance (`basedOn`) and table conditional styles.

use super::props::{shd_fill, Bdrs, PPr, RPr};
use crate::{color::{Rgb, Theme}, xml::{self, attr, child, children, elems, is, num, tag, wval}};
use roxmltree::Node;
use std::{collections::HashMap, rc::Rc};

#[derive(Clone, Copy, PartialEq, Eq, Debug)] enum Kind { Para, Char, Table, Other }
#[derive(Clone, Default, Debug)] pub struct Cond { pub rpr: RPr, pub ppr: PPr, pub shd: Option<Option<Rgb>>, pub borders: Bdrs }
impl Cond {
    fn overlay(&mut self, o: &Cond) { self.rpr.overlay(&o.rpr); self.ppr.overlay(&o.ppr); if o.shd.is_some() { self.shd = o.shd; } self.borders.overlay(&o.borders); }
}

#[derive(Clone, Default, Debug)]
pub struct TblStyle { pub borders: Bdrs, pub whole: Cond, pub conds: HashMap<String, Cond>, pub row_band: usize, pub col_band: usize }
#[derive(Clone, Debug)]
struct Def { kind: Kind, name: String, based_on: Option<String>, ppr: PPr, rpr: RPr, tbl: TblStyle, is_default: bool }

#[derive(Default)]
pub struct Styles {
    pub def_ppr: PPr, pub def_rpr: RPr,
    resolved_p: HashMap<String, Rc<(PPr, RPr)>>, resolved_c: HashMap<String, Rc<RPr>>, resolved_t: HashMap<String, Rc<TblStyle>>,
    headings: HashMap<String, u8>, default_p: Option<String>, default_t: Option<String>,
}

fn heading_from_name(name: &str) -> Option<u8> {
    let n = name.trim().to_lowercase();
    let d: u8 = n.strip_prefix("heading").or_else(|| n.strip_prefix("标题"))?.trim().parse().ok()?;
    (1..=9).contains(&d).then_some(d)
}

fn parse_cond(n: Node, theme: &Theme) -> Cond {
    let mut c = Cond::default();
    for e in elems(n) {
        match tag(e) {
            ("w", "rPr") => c.rpr = RPr::parse(e, theme),
            ("w", "pPr") => c.ppr = PPr::parse(e, theme),
            ("w", "tcPr") => {
                if let Some(b) = child(e, "w", "tcBorders") { c.borders = Bdrs::parse(b, theme); }
                if let Some(f) = child(e, "w", "shd").and_then(|s| shd_fill(s, theme)) { c.shd = Some(f); }
            }
            ("w", "tblPr") => if let Some(b) = child(e, "w", "tblBorders") { c.borders.overlay(&Bdrs::parse(b, theme)); },
            _ => {}
        }
    }
    c
}

impl Styles {
    pub fn parse(xml_text: Option<&str>, theme: &Theme) -> Styles {
        let mut s = Styles::default();
        let Some(doc) = xml_text.and_then(|t| roxmltree::Document::parse_with_options(t, xml::OPTS).ok()) else { return s };
        let (mut defs, mut order) = (HashMap::new(), Vec::new());
        for n in elems(doc.root_element()) {
            if is(n, "w", "docDefaults") {
                if let Some(r) = child(n, "w", "rPrDefault").and_then(|d| child(d, "w", "rPr")) { s.def_rpr = RPr::parse(r, theme); }
                if let Some(p) = child(n, "w", "pPrDefault").and_then(|d| child(d, "w", "pPr")) { s.def_ppr = PPr::parse(p, theme); }
            } else if is(n, "w", "style") {
                let Some(id) = attr(n, "w", "styleId") else { continue };
                let kind = match attr(n, "w", "type") { Some("paragraph") => Kind::Para, Some("character") => Kind::Char, Some("table") => Kind::Table, _ => Kind::Other };
                let mut d = Def {
                    kind, name: child(n, "w", "name").and_then(wval).unwrap_or("").into(),
                    based_on: child(n, "w", "basedOn").and_then(wval).map(str::to_string),
                    ppr: child(n, "w", "pPr").map(|p| PPr::parse(p, theme)).unwrap_or_default(),
                    rpr: child(n, "w", "rPr").map(|r| RPr::parse(r, theme)).unwrap_or_default(),
                    tbl: TblStyle::default(), is_default: attr(n, "w", "default").is_some_and(|v| xml::on_off(Some(v))),
                };
                if kind == Kind::Table {
                    d.tbl.whole = parse_cond(n, theme);
                    if let Some(tp) = child(n, "w", "tblPr") {
                        if let Some(b) = child(tp, "w", "tblBorders") { d.tbl.borders = Bdrs::parse(b, theme); }
                        d.tbl.row_band = num(child(tp, "w", "tblStyleRowBandSize").and_then(wval)).unwrap_or(1);
                        d.tbl.col_band = num(child(tp, "w", "tblStyleColBandSize").and_then(wval)).unwrap_or(1);
                    }
                    for sp in children(n, "w", "tblStylePr") { if let Some(t) = attr(sp, "w", "type") { d.tbl.conds.insert(t.into(), parse_cond(sp, theme)); } }
                }
                order.push(id.to_string()); defs.insert(id.to_string(), d);
            }
        }
        for id in &order {
            let d = &defs[id];
            let ch = chain(&defs, id);
            match d.kind {
                Kind::Para => {
                    if d.is_default && s.default_p.is_none() { s.default_p = Some(id.clone()); }
                    let (mut ppr, mut rpr) = (PPr::default(), RPr::default());
                    for sid in ch.iter().rev() { let sd = &defs[sid]; ppr.overlay(&sd.ppr); rpr.overlay(&sd.rpr); }
                    if ppr.outline != Some(9) {
                        let lvl = ppr.outline.filter(|&l| l < 9).map(|l| l + 1)
                            .or_else(|| ch.iter().find_map(|sid| heading_from_name(&defs[sid].name)))
                            .or_else(|| ch.iter().find_map(|sid| heading_from_name(sid)));
                        if let Some(l) = lvl { s.headings.insert(id.clone(), l); }
                    }
                    s.resolved_p.insert(id.clone(), Rc::new((ppr, rpr)));
                }
                Kind::Char => {
                    let mut rpr = RPr::default();
                    for sid in ch.iter().rev() { rpr.overlay(&defs[sid].rpr); }
                    s.resolved_c.insert(id.clone(), Rc::new(rpr));
                }
                Kind::Table => {
                    if d.is_default && s.default_t.is_none() { s.default_t = Some(id.clone()); }
                    let mut t = TblStyle { row_band: 1, col_band: 1, ..Default::default() };
                    for sid in ch.iter().rev() {
                        let sd = &defs[sid];
                        t.borders.overlay(&sd.tbl.borders); t.whole.overlay(&sd.tbl.whole);
                        t.whole.ppr.overlay(&sd.ppr); t.whole.rpr.overlay(&sd.rpr);
                        for (k, c) in &sd.tbl.conds { t.conds.entry(k.clone()).or_default().overlay(c); }
                        t.row_band = sd.tbl.row_band.max(1); t.col_band = sd.tbl.col_band.max(1);
                    }
                    s.resolved_t.insert(id.clone(), Rc::new(t));
                }
                Kind::Other => {}
            }
        }
        s
    }

    pub fn para(&self, style: Option<&str>) -> Option<Rc<(PPr, RPr)>> { self.resolved_p.get(style.filter(|s| self.resolved_p.contains_key(*s)).or(self.default_p.as_deref())?).cloned() }
    pub fn default_para(&self) -> Option<&str> { self.default_p.as_deref() }
    pub fn char(&self, style: &str) -> Option<Rc<RPr>> { self.resolved_c.get(style).cloned() }
    pub fn table(&self, style: Option<&str>) -> Option<Rc<TblStyle>> { self.resolved_t.get(style.filter(|s| self.resolved_t.contains_key(*s)).or(self.default_t.as_deref())?).cloned() }
    pub fn heading(&self, style: Option<&str>) -> Option<u8> { self.headings.get(style.filter(|s| self.resolved_p.contains_key(*s)).or(self.default_p.as_deref())?).copied() }
}

fn chain(defs: &HashMap<String, Def>, id: &str) -> Vec<String> {
    let (mut out, mut cur) = (vec![id.to_string()], id);
    while let Some(b) = defs.get(cur).and_then(|d| d.based_on.as_deref()) {
        if out.len() > 24 || out.iter().any(|o| o == b) || !defs.contains_key(b) { break; }
        out.push(b.to_string()); cur = b;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    const NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;
    #[test]
    fn style_chain_overlays_base_to_leaf() {
        let xml = format!(r#"<w:styles {NS}><w:docDefaults><w:rPrDefault><w:rPr><w:sz w:val="21"/></w:rPr></w:rPrDefault></w:docDefaults>
            <w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:pPr><w:jc w:val="both"/></w:pPr><w:rPr><w:sz w:val="24"/></w:rPr></w:style>
            <w:style w:type="paragraph" w:styleId="H1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:pPr><w:keepNext/><w:spacing w:before="240"/></w:pPr><w:rPr><w:b/></w:rPr></w:style>
            <w:style w:type="paragraph" w:styleId="H1b"><w:name w:val="My"/><w:basedOn w:val="H1"/><w:rPr><w:sz w:val="32"/></w:rPr></w:style>
            <w:style w:type="paragraph" w:styleId="Out"><w:name w:val="Out"/><w:pPr><w:outlineLvl w:val="1"/></w:pPr></w:style></w:styles>"#);
        let s = Styles::parse(Some(&xml), &Theme::default());
        assert_eq!(s.def_rpr.size, Some(21.0));
        let r = s.para(Some("H1b")).unwrap();
        assert_eq!((r.0.jc, r.0.before, r.1.b, r.1.size), (Some(super::super::props::Jc::Both), Some(240.0), Some(true), Some(32.0)));
        assert_eq!(s.para(None).unwrap().1.size, Some(24.0));
        assert_eq!((s.heading(Some("H1")), s.heading(Some("H1b")), s.heading(Some("Out")), s.heading(Some("Normal"))), (Some(1), Some(1), Some(2), None));
    }
    #[test]
    fn table_style_conditions_merge_along_chain() {
        let xml = format!(r#"<w:styles {NS}><w:style w:type="table" w:styleId="A"><w:name w:val="A"/><w:tblPr><w:tblBorders><w:top w:val="single" w:sz="4"/></w:tblBorders></w:tblPr>
            <w:tblStylePr w:type="firstRow"><w:rPr><w:b/></w:rPr><w:tcPr><w:shd w:val="clear" w:fill="4472C4"/></w:tcPr></w:tblStylePr></w:style>
            <w:style w:type="table" w:styleId="B"><w:name w:val="B"/><w:basedOn w:val="A"/><w:tblStylePr w:type="firstRow"><w:rPr><w:color w:val="FFFFFF"/></w:rPr></w:tblStylePr></w:style></w:styles>"#);
        let t = Styles::parse(Some(&xml), &Theme::default()).table(Some("B")).unwrap();
        let f = &t.conds["firstRow"];
        assert_eq!((f.rpr.b, f.rpr.color, f.shd, t.borders.top.is_some()), (Some(true), Some(Some(Rgb(255, 255, 255))), Some(Some(Rgb(0x44, 0x72, 0xC4))), true));
    }
}
