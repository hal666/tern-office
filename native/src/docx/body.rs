//! Paragraphs, runs, fields, notes, headers and footers.

use super::{drawing::Drawn, math::omml_to_tex, numbering::{bullet_char, roman_lower, Label, Suff}, props::{is_cjk, Jc, LineRule, PPr, RPr, UKind, Vert}, pbr, Ctx, Field, NoteRef, OutlineItem, Phase};
use crate::{color::Rgb, css::{self, push_class, Side}, node::Node, xml::{self, attr, child, children, elems, is, tag}};
use roxmltree::Node as X;

const WORD_ACTIONS: &str = r#"{"click":"word-select","dblclick":"word-edit"}"#;
pub enum Item { Seg(Seg), Node(Node), PageBreak }
pub struct Seg { pub key: Option<PClass>, pub extra: String, pub href: Option<String>, pub text: String }
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct PClass { pub bold: bool, pub color: Option<Rgb>, pub size: Option<f64>, pub font: Option<&'static str> }
struct PState { items: Vec<Item>, sides: Vec<Node>, href: Option<String>, external: bool }

#[inline] fn font_for(r: &RPr) -> Option<&'static str> { css::font_pair(r.font_ascii.as_deref().unwrap_or(""), r.font_ea.as_deref().unwrap_or("")) }
#[inline] pub fn pclass(r: &RPr) -> PClass { PClass { bold: r.b == Some(true), color: r.color.flatten().filter(|c| *c != Rgb::BLACK), size: r.size, font: font_for(r) } }
#[inline] pub fn run_key(r: &RPr) -> PClass {
    PClass { bold: r.b == Some(true), color: r.color.flatten().filter(|c| *c != Rgb::BLACK), size: if matches!(r.vert, Some(Vert::Sup | Vert::Sub)) { None } else { r.size }, font: font_for(r) }
}
pub fn key_diff(key: &PClass, pc: &PClass, out: &mut String) {
    if key.bold != pc.bold { push_class(out, if key.bold { "b" } else { "nb" }); }
    if key.color != pc.color { css::fg_to(out, key.color.unwrap_or(Rgb::BLACK)); }
    if key.size.is_some() && key.size != pc.size { if let Some(sz) = key.size { css::size_to(out, sz); } }
    if key.font.is_some() && key.font != pc.font { push_class(out, key.font.unwrap_or("")); }
}
pub fn run_extra(r: &RPr) -> String {
    let mut s = String::new();
    if r.i == Some(true) { push_class(&mut s, "i"); }
    match (r.u.filter(|k| *k != UKind::None), r.strike == Some(true) || r.dstrike == Some(true)) {
        (Some(_), true) => push_class(&mut s, "us"), (Some(UKind::Double), false) => push_class(&mut s, "uu"),
        (Some(UKind::Dotted), false) => push_class(&mut s, "ud"), (Some(UKind::Dash), false) => push_class(&mut s, "uh"),
        (Some(UKind::Wave), false) => push_class(&mut s, "uw"), (Some(_), false) => push_class(&mut s, "u"),
        (None, true) => push_class(&mut s, "s"), (None, false) => {}
    }
    if let Some(c) = r.highlight.flatten().or_else(|| r.shd.flatten()) { css::bg_to(&mut s, c); }
    match r.vert { Some(Vert::Sup) => push_class(&mut s, "sup"), Some(Vert::Sub) => push_class(&mut s, "sub"), _ => {} }
    if r.caps == Some(true) { push_class(&mut s, "cap"); } else if r.small_caps == Some(true) { push_class(&mut s, "scap"); }
    s
}
fn dominant(items: &[Item]) -> Option<PClass> {
    let mut tally: Vec<(PClass, usize)> = Vec::new();
    for it in items {
        if let Item::Seg(Seg { key: Some(k), text, .. }) = it {
            let n = text.chars().count();
            if let Some((_, w)) = tally.iter_mut().find(|(c, _)| *c == *k) { *w += n; } else { tally.push((*k, n)); }
        }
    }
    tally.into_iter().fold(None::<(PClass, usize)>, |best, cur| if best.is_none_or(|(_, bw)| cur.1 > bw) { Some(cur) } else { best }).map(|(k, _)| k)
}
fn push_seg(items: &mut Vec<Item>, key: Option<PClass>, extra: String, href: Option<String>, text: String) {
    if text.is_empty() { return; }
    if let Some(Item::Seg(last)) = items.last_mut() { if last.key == key && last.extra == extra && last.href == href { last.text.push_str(&text); return; } }
    items.push(Item::Seg(Seg { key, extra, href, text }));
}
fn hyperlink_target(instr: &str) -> Option<String> {
    let rest = instr.trim_start().strip_prefix("HYPERLINK").or_else(|| instr.trim_start().strip_prefix("hyperlink"))?;
    if rest.split_whitespace().any(|w| w == "\\l") { return None; }
    let s = rest.find('"')?; let e = rest[s + 1..].find('"')?;
    let url = &rest[s + 1..s + 1 + e];
    (url.contains("://") || url.starts_with("mailto:")).then(|| url.into())
}
fn paragraph_reason(p: X, split: bool, restricted: bool) -> Option<&'static str> {
    if split { return Some("pageBreak"); }
    if p.ancestors().any(|n| is(n, "w", "sdt")) { return Some("control"); }
    p.descendants().filter(X::is_element).find_map(|n| match tag(n) {
        ("w", "fldSimple" | "fldChar" | "instrText") => Some("field"), ("w", "bookmarkStart" | "bookmarkEnd") => Some("bookmark"),
        ("w", "commentRangeStart" | "commentRangeEnd" | "commentReference") => Some("comment"), ("w", "permStart" | "permEnd") => Some("range"),
        ("w", "sdt") => Some("control"), ("w", "hyperlink") => Some("link"), ("w", "drawing" | "pict" | "object") => Some("drawing"),
        ("m", "oMath" | "oMathPara") => Some("math"), ("w", "footnoteReference" | "endnoteReference") => Some("note"), _ => None,
    }).or(restricted.then_some("range"))
}

impl Ctx<'_> {
    pub fn block_child(&mut self, c: X, out: &mut Vec<Node>) {
        match tag(c) {
            ("w", "p") => self.paragraph(c, out),
            ("w", "tbl") => { let top = self.depth == 0 && self.tbl.is_none() && self.outline_on; out.extend(self.table(c, top)); }
            ("w", "sdt") => if let Some(ct) = child(c, "w", "sdtContent") { self.blocks(ct, out); },
            ("w", "sdtContent" | "ins" | "moveTo" | "customXml" | "smartTag" | "txbxContent") => self.blocks(c, out),
            ("mc", "AlternateContent") => if let Some(ch) = elems(c).find(|e| is(*e, "mc", "Choice")).or_else(|| elems(c).find(|e| is(*e, "mc", "Fallback"))) { self.blocks(ch, out); },
            _ => {}
        }
    }
    pub fn blocks(&mut self, root: X, out: &mut Vec<Node>) { for c in elems(root) { self.block_child(c, out); } }

    pub fn paragraph(&mut self, p: X, out: &mut Vec<Node>) {
        self.fields.retain(|f| f.phase == Phase::Result);
        let ppr_node = child(p, "w", "pPr");
        let dppr = ppr_node.map(|n| PPr::parse(n, &self.theme)).unwrap_or_default();
        let style = dppr.style.clone();
        let sty = self.styles.para(style.as_deref());
        let (mut rpr, mut ppr) = (self.styles.def_rpr.clone(), self.styles.def_ppr.clone());
        if let Some(t) = &self.tbl { ppr.overlay(&t.ppr); rpr.overlay(&t.rpr); }
        if let Some(s) = &sty { ppr.overlay(&s.0); rpr.overlay(&s.1); }
        let mark_node = ppr_node.and_then(|n| child(n, "w", "rPr"));
        let mark_rpr = mark_node.map(|n| RPr::parse(n, &self.theme)).unwrap_or_default();
        let num_id = dppr.num_id.or(ppr.num_id).filter(|&n| n != 0);
        let ilvl = dppr.ilvl.or_else(|| if dppr.num_id.is_some() { None } else {
            ppr.ilvl.or_else(|| style.as_deref().or(self.styles.default_para()).and_then(|s| self.numbering.level_for_style(num_id?, s)))
        }).unwrap_or(0);
        let label: Option<Label> = num_id.and_then(|n| self.numbering.label(n, ilvl));
        if let Some(l) = &label { ppr.overlay(&l.ppr); }
        ppr.overlay(&dppr);

        let level = match dppr.outline { Some(o) => (o < 9).then_some(o + 1), None => self.styles.heading(style.as_deref()) };
        let mut st = PState { items: Vec::new(), sides: Vec::new(), href: None, external: false };
        if let Some((extra, text)) = self.prefix.take() { st.items.push(Item::Seg(Seg { key: None, extra, href: None, text })); }
        for c in elems(p) { if !is(c, "w", "pPr") { self.inline(c, &rpr, &mut st); } }
        let pc = dominant(&st.items).unwrap_or_else(|| {
            if mark_node.is_some() && !p.descendants().any(|n| matches!(tag(n), ("w", "r" | "hyperlink" | "fldSimple") | ("m", "oMath"))) {
                let mut pr = rpr.clone(); pr.overlay(&mark_rpr); pclass(&pr)
            } else { pclass(&rpr) }
        });

        let size_hp = pc.size.or(rpr.size).unwrap_or(21.0);
        let size_px = size_hp / 2.0 * 4.0 / 3.0;
        let tw_of = |tw: Option<f64>, chars: Option<f64>| tw.or(chars.map(|c| c / 100.0 * size_hp / 2.0 * 20.0));
        let max_indent = (self.avail * 0.7).max(60.0);
        let (left_px, right_px, first_px) = ((tw_of(ppr.left, ppr.left_chars).unwrap_or(0.0) / 15.0).clamp(0.0, max_indent), (ppr.right.unwrap_or(0.0) / 15.0).clamp(0.0, max_indent), tw_of(ppr.first, ppr.first_chars).unwrap_or(0.0) / 15.0);

        let mut p_cls = String::with_capacity(32);
        match ppr.jc { Some(Jc::Center) => push_class(&mut p_cls, "ac"), Some(Jc::Right) => push_class(&mut p_cls, "ar"), Some(Jc::Both) => push_class(&mut p_cls, "aj"), _ => {} }
        css::step_to(&mut p_cls, "pl", left_px, 4.0, 1, 200); css::step_to(&mut p_cls, "pr", right_px, 4.0, 1, 200);
        let same_style = |sib: Option<X>| sib.filter(|s| is(*s, "w", "p")).is_some_and(|s| child(s, "w", "pPr").and_then(|pp| child(pp, "w", "pStyle")).and_then(xml::wval) == style.as_deref());
        let mut before = if ppr.before_auto == Some(true) { 14.0 } else { ppr.before.map(|t| t / 15.0).or(ppr.before_lines.map(|l| l / 100.0 * size_px * 1.2)).unwrap_or(0.0) };
        let mut after = if ppr.after_auto == Some(true) { 14.0 } else { ppr.after.map(|t| t / 15.0).or(ppr.after_lines.map(|l| l / 100.0 * size_px * 1.2)).unwrap_or(0.0) };
        if ppr.contextual == Some(true) { if same_style(p.prev_sibling_element()) { before = 0.0; } if same_style(p.next_sibling_element()) { after = 0.0; } }
        css::step_to(&mut p_cls, "mt", before, 2.0, 1, 100); css::step_to(&mut p_cls, "mb", after, 2.0, 1, 100);
        match (ppr.line, ppr.line_rule.unwrap_or(LineRule::Auto)) {
            (Some(l), LineRule::Auto) if (l - 240.0).abs() > 6.0 => css::step_to(&mut p_cls, "lh", l / 240.0 * 1.15, 0.05, 10, 80),
            (Some(l), LineRule::Exact) => css::step_to(&mut p_cls, "lp", l / 15.0, 1.0, 6, 160),
            (Some(l), LineRule::AtLeast) => css::step_to(&mut p_cls, "lp", (l / 15.0).max(size_px * 1.2), 1.0, 6, 160),
            _ => {}
        }
        if let Some(Some(c)) = ppr.shd { css::bg_to(&mut p_cls, c); }
        for (side, b) in [(Side::Top, ppr.borders.top), (Side::Left, ppr.borders.left), (Side::Bottom, ppr.borders.bottom), (Side::Right, ppr.borders.right)] {
            if let Some(b) = b.and_then(|b| b.border()) { css::border(&mut p_cls, side, b); }
        }
        key_diff(&pc, &PClass::default(), &mut p_cls);

        let (mut lead, hang) = (Vec::new(), if first_px < -2.0 { -first_px } else { 0.0 });
        if let Some(l) = &label {
            let mut lrpr = rpr.clone(); lrpr.overlay(&mark_rpr); lrpr.overlay(&l.rpr);
            let mut span_cls = String::from("lbl");
            key_diff(&run_key(&lrpr), &pc, &mut span_cls); push_class(&mut span_cls, &run_extra(&lrpr));
            let suffix = match l.suff { Suff::Tab => "\t", Suff::Space => " ", Suff::Nothing => "" };
            let lsize_px = lrpr.size.unwrap_or(size_hp) / 2.0 * 4.0 / 3.0;
            let est: f64 = l.text.chars().map(|c| if is_cjk(c) { lsize_px } else { lsize_px * 0.62 }).sum();
            let text = if hang > 0.0 {
                css::step_to(&mut span_cls, "ml", hang, 4.0, 1, 100);
                if est + 2.0 <= hang && l.suff == Suff::Tab { css::width_to(&mut span_cls, hang); l.text.clone() }
                else { format!("{}{}", l.text, if l.suff == Suff::Nothing { "" } else { " " }) }
            } else {
                if first_px >= 2.0 { if let Some(c) = css::width(first_px) { lead.push(Node::el("span").class(&format!("in {c}"))); } }
                format!("{}{}", l.text, suffix)
            };
            lead.push(Node::el("span").class(&span_cls).text(text));
        } else if hang > 0.0 { if let Some(c) = css::pull_left(hang) { lead.push(Node::el("span").class(&format!("in {c}"))); } }
        else if first_px >= 2.0 { if let Some(c) = css::width(first_px) { lead.push(Node::el("span").class(&format!("in {c}"))); } }

        if ppr.page_break_before == Some(true) { out.push(pbr()); }
        let mut heading = level.filter(|_| self.outline_on).and_then(|level| {
            let (mut text, mut sp) = (String::new(), false);
            for it in &st.items {
                if let Item::Seg(s) = it {
                    for ch in s.text.chars() { if ch.is_whitespace() { sp = !text.is_empty(); } else { if sp { text.push(' '); sp = false; } text.push(ch); } }
                }
            }
            (!text.is_empty()).then(|| (level, text.chars().take(120).collect()))
        });

        let (mut groups, mut cur) = (Vec::new(), Vec::new());
        for it in st.items { if matches!(it, Item::PageBreak) { groups.push((std::mem::take(&mut cur), true)); } else { cur.push(it); } }
        groups.push((cur, false));
        let (n_groups, offset) = (groups.len(), p.range().start);
        let blocked = self.blocked_edits.as_ref().map(|skip| skip.contains(&offset));
        let editable = n_groups == 1 && blocked == Some(false) && crate::edit::word::editable_paragraph(p);
        let reason = blocked.filter(|_| !editable).and_then(|restricted| paragraph_reason(p, n_groups != 1, restricted));
        let mut lead = Some(lead);
        for (gi, (items, brk)) in groups.into_iter().enumerate() {
            let (first, last) = (gi == 0, gi + 1 == n_groups);
            let has_lead = first && lead.as_ref().is_some_and(|l| !l.is_empty());
            if items.is_empty() && !has_lead && !first && last { break; }
            if items.is_empty() && !has_lead && brk && first { out.push(pbr()); continue; }
            let anchor = heading.take_if(|_| n_groups == 1 || items.iter().any(|i| matches!(i, Item::Seg(s) if !s.text.trim().is_empty())));
            let mut node = build_p(p_cls.trim(), &pc, if first { lead.take().unwrap_or_default() } else { Vec::new() }, items);
            if let Some(reason) = reason { node = node.prop("wordReason", reason); }
            if editable || anchor.is_some() {
                let mut key = String::with_capacity(12);
                key.push_str(if editable { "wp" } else { "wh" }); css::push_u64(&mut key, offset as u64);
                if let Some((level, text)) = anchor { self.outline.push(OutlineItem { text, level, key: key.clone(), block: out.len() }); }
                node = node.prop("key", key);
                if editable { node = node.raw_prop("actions", WORD_ACTIONS); }
            }
            out.push(node);
            if brk { out.push(pbr()); }
        }
        out.extend(st.sides);
    }

    fn inline_children(&mut self, n: X, base: &RPr, st: &mut PState) { for c in elems(n) { self.inline(c, base, st); } }
    fn effective_href(&self, st: &PState) -> Option<String> { st.href.clone().or_else(|| self.fields.iter().rev().find_map(|f| f.href.clone())) }

    fn inline(&mut self, c: X, base: &RPr, st: &mut PState) {
        match tag(c) {
            ("w", "r") => self.run(c, base, st),
            ("w", "hyperlink") => {
                let target = attr(c, "r", "id").and_then(|id| self.rels.get(id)).filter(|r| r.external).map(|r| r.target.clone());
                let saved = (st.href.take(), st.external); st.external = target.is_some(); st.href = target;
                self.inline_children(c, base, st); st.href = saved.0; st.external = saved.1;
            }
            ("w", "fldSimple") => {
                let instr = attr(c, "w", "instr").unwrap_or("");
                self.fields.push(Field { phase: Phase::Result, instr: instr.into(), href: hyperlink_target(instr) });
                self.inline_children(c, base, st); self.fields.pop();
            }
            ("w", "ins" | "moveTo" | "smartTag" | "customXml" | "dir" | "bdo" | "sdtContent") => self.inline_children(c, base, st),
            ("w", "sdt") => if let Some(ct) = child(c, "w", "sdtContent") { self.inline_children(ct, base, st); },
            ("m", "oMathPara") => for m in children(c, "m", "oMath") { self.math(m, true, st); },
            ("m", "oMath") => self.math(c, false, st),
            ("mc", "AlternateContent") => {
                let (b, s) = (st.items.len(), st.sides.len());
                if let Some(ch) = elems(c).find(|e| is(*e, "mc", "Choice")) { self.inline_children(ch, base, st); }
                if st.items.len() == b && st.sides.len() == s { if let Some(fb) = elems(c).find(|e| is(*e, "mc", "Fallback")) { self.inline_children(fb, base, st); } }
            }
            ("w", "drawing" | "pict" | "object") => { let mut d = Drawn::default(); self.draw(c, &mut d); st.items.extend(d.inline.into_iter().map(Item::Node)); st.sides.extend(d.sides); }
            _ => {}
        }
    }
    fn math(&mut self, m: X, display: bool, st: &mut PState) { let tex = omml_to_tex(m); if !tex.is_empty() { st.items.push(Item::Node(Node::kind("math").prop("text", tex).prop("display", display))); } }
    fn hidden(&self, vanish: bool) -> bool { vanish || self.fields.iter().any(|f| f.phase == Phase::Instr) }

    fn flush(&mut self, st: &mut PState, rpr: &RPr, buf: &mut String) {
        if buf.is_empty() { return; }
        let (text, mut extra, href) = (std::mem::take(buf), run_extra(rpr), self.effective_href(st));
        if href.is_some() && st.external && rpr.color.is_none() {
            let pfx = if rpr.u == Some(UKind::None) { "lnk nu" } else { "lnk" };
            extra = if extra.is_empty() { pfx.into() } else { format!("{pfx} {extra}") };
        }
        push_seg(&mut st.items, Some(run_key(rpr)), extra, href, text);
    }

    fn run(&mut self, r: X, base: &RPr, st: &mut PState) {
        let owned;
        let rpr: &RPr = if let Some(d) = child(r, "w", "rPr") {
            let d = RPr::parse(d, &self.theme); let mut r2 = base.clone();
            if let Some(c) = d.rstyle.as_deref().and_then(|s| self.styles.char(s)) { r2.overlay(&c); }
            r2.overlay(&d); owned = r2; &owned
        } else { base };
        let (vanish, mut buf) = (rpr.vanish == Some(true), String::new());
        for c in elems(r) {
            match tag(c) {
                ("w", "t") if !self.hidden(vanish) => xml::push_text(c, &mut buf),
                ("w", "tab" | "ptab") if !self.hidden(vanish) => buf.push('\t'),
                ("w", "cr") if !self.hidden(vanish) => buf.push('\n'),
                ("w", "noBreakHyphen") if !self.hidden(vanish) => buf.push('\u{2011}'),
                ("w", "br") if !self.hidden(vanish) => match attr(c, "w", "type") {
                    Some("page") => { self.flush(st, rpr, &mut buf); st.items.push(Item::PageBreak); }
                    Some("column") => {} _ => buf.push('\n'),
                },
                ("w", "sym") if !self.hidden(vanish) => if let Some(ch) = attr(c, "w", "char").and_then(|h| u32::from_str_radix(h.trim_start_matches("0x"), 16).ok()).and_then(char::from_u32) {
                    buf.push_str(&bullet_char(&ch.to_string(), attr(c, "w", "font")));
                },
                ("w", "fldChar") => match attr(c, "w", "fldCharType") {
                    Some("begin") => { self.flush(st, rpr, &mut buf); self.fields.push(Field { phase: Phase::Instr, instr: String::new(), href: None }); }
                    Some("separate") => { self.flush(st, rpr, &mut buf); if let Some(f) = self.fields.last_mut() { f.phase = Phase::Result; f.href = hyperlink_target(&f.instr); } }
                    Some("end") => { self.flush(st, rpr, &mut buf); self.fields.pop(); } _ => {}
                },
                ("w", "instrText") => if let Some(f) = self.fields.last_mut().filter(|f| f.phase == Phase::Instr) { xml::push_text(c, &mut f.instr); },
                ("w", "footnoteReference" | "endnoteReference") if !self.hidden(vanish) => {
                    self.flush(st, rpr, &mut buf);
                    if let Some(id) = attr(c, "w", "id") {
                        let mut r2 = rpr.clone(); r2.vert = Some(Vert::Sup);
                        let mut b2 = self.note_number(c.tag_name().name() == "endnoteReference", id);
                        self.flush(st, &r2, &mut b2);
                    }
                }
                ("w", "drawing" | "pict" | "object") | ("mc", "AlternateContent") if !self.hidden(vanish) => {
                    self.flush(st, rpr, &mut buf); let mut d = Drawn::default(); self.draw(c, &mut d);
                    st.items.extend(d.inline.into_iter().map(Item::Node)); st.sides.extend(d.sides);
                }
                ("w", "ruby") => if let Some(bn) = child(c, "w", "rubyBase") { self.flush(st, rpr, &mut buf); for rr in children(bn, "w", "r") { self.run(rr, base, st); } },
                _ => {}
            }
        }
        self.flush(st, rpr, &mut buf);
    }

    fn note_number(&mut self, endnote: bool, id: &str) -> String {
        let idx = self.notes.iter().filter(|n| n.endnote == endnote).position(|n| n.id == id).unwrap_or_else(|| {
            self.notes.push(NoteRef { endnote, id: id.into() }); self.notes.iter().filter(|n| n.endnote == endnote).count() - 1
        });
        if endnote { roman_lower(idx + 1) } else { (idx + 1).to_string() }
    }

    pub fn render_notes(&mut self) -> Vec<Node> {
        let (mut out, mut cur, mut cur_w) = (Vec::new(), Node::el("div").class("notes"), 0usize);
        for endnote in [false, true] {
            let refs: Vec<String> = self.notes.iter().filter(|n| n.endnote == endnote).map(|n| n.id.clone()).collect();
            if refs.is_empty() { continue; }
            let Some(part) = super::rel_part(&self.main_rels, if endnote { "/endnotes" } else { "/footnotes" }) else { continue };
            let Some(text) = self.pkg.text(&part) else { continue };
            let Ok(doc) = roxmltree::Document::parse_with_options(&text, xml::OPTS) else { continue };
            let (saved_rels, saved_ol, saved_av) = (std::mem::replace(&mut self.rels, self.pkg.rels(&part).unwrap_or_default()), std::mem::replace(&mut self.outline_on, false), self.avail);
            for (i, id) in refs.iter().enumerate() {
                let Some(note) = children(doc.root_element(), "w", if endnote { "endnote" } else { "footnote" }).find(|n| attr(*n, "w", "id") == Some(id.as_str())) else { continue };
                self.prefix = Some(("sup".into(), format!("{} ", if endnote { roman_lower(i + 1) } else { (i + 1).to_string() })));
                let mut nodes = Vec::new(); self.blocks(note, &mut nodes); self.prefix = None;
                for n in nodes { cur_w += n.weight(); cur.push(n); }
                if cur_w >= 1200 { out.push(std::mem::replace(&mut cur, Node::el("div").class("notes"))); cur_w = 0; }
            }
            self.rels = saved_rels; self.outline_on = saved_ol; self.avail = saved_av;
        }
        if !cur.children.is_empty() { out.push(cur); }
        out
    }

    pub fn header_footer(&mut self, sect: X, kind: &str) -> Option<Vec<Node>> {
        let id = attr(children(sect, "w", kind).find(|r| attr(*r, "w", "type") == Some("default"))?, "r", "id")?;
        let part = self.rels.get(id)?.target.clone();
        let text = self.pkg.text(&part)?; let doc = roxmltree::Document::parse_with_options(&text, xml::OPTS).ok()?;
        let (saved_rels, saved_fields) = (std::mem::replace(&mut self.rels, self.pkg.rels(&part).unwrap_or_default()), std::mem::take(&mut self.fields));
        let mut nodes = Vec::new(); self.blocks(doc.root_element(), &mut nodes);
        self.rels = saved_rels; self.fields = saved_fields;
        nodes.iter().any(super::has_content).then_some(nodes)
    }
}

fn build_p(cls: &str, pc: &PClass, mut kids: Vec<Node>, items: Vec<Item>) -> Node {
    let (mut p, mut lead_text) = (Node::el("p").class(cls), None::<String>);
    for it in items {
        match it {
            Item::Seg(s) => {
                let mut c = String::new();
                if let Some(k) = &s.key { key_diff(k, pc, &mut c); }
                push_class(&mut c, &s.extra);
                if kids.is_empty() && lead_text.is_none() && c.is_empty() && s.href.is_none() && !s.text.is_empty() { lead_text = Some(s.text); }
                else { let mut n = Node::el("span").class(&c).text(s.text); if let Some(h) = s.href { n = n.prop("href", h); } kids.push(n); }
            }
            Item::Node(n) => kids.push(n), Item::PageBreak => {}
        }
    }
    if let Some(t) = lead_text { p = p.text(t); } else if kids.is_empty() { return p.text("\u{00A0}").prop("wordBlank", true); }
    p.children = kids; p
}
