//! .docx rendering into paginated TSP node JSON with outline & light-edit anchors.

mod body; mod drawing; mod math; mod numbering; mod props; mod styles; mod table;

use crate::{color::Theme, css, node::Node, out::Out, pkg::{Package, Rels}, xml::{self, attr, child, children, elems, is}};
use numbering::Numbering;
use props::{PPr, RPr};
use roxmltree::Node as X;
use serde_json::{json, Value};
use std::{collections::BTreeMap, rc::Rc};
use styles::Styles;

const PART_BUDGET: usize = 4000;
const PREFER_TAIL: f64 = 0.25;
const MAX_MARGIN: f64 = 96.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum Phase { Instr, Result }
pub struct Field { pub phase: Phase, pub instr: String, pub href: Option<String> }
pub struct TblLayer { pub ppr: PPr, pub rpr: RPr }
pub struct NoteRef { pub endnote: bool, pub id: String }
pub struct OutlineItem { pub text: String, pub level: u8, pub key: String, pub block: usize }

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Geom { pub w: f64, pub left: f64, pub right: f64, pub top: f64, pub bottom: f64 }
impl Geom {
    pub const DEFAULT: Geom = Geom { w: 794.0, left: MAX_MARGIN, right: MAX_MARGIN, top: MAX_MARGIN, bottom: MAX_MARGIN };
    fn same(&self, o: &Geom) -> bool { let r = |v: f64| (v / 4.0).round(); r(self.w) == r(o.w) && r(self.left) == r(o.left) && r(self.right) == r(o.right) }
    fn content_width(&self) -> f64 { (self.w - self.left - self.right).max(120.0) }
    fn class(&self) -> String {
        let mut s = String::from("pg");
        for c in [css::max_width(self.w), css::pad_left(self.left), css::pad_right(self.right), css::pad_top(self.top), css::pad_bottom(self.bottom)].into_iter().flatten() { css::push_class(&mut s, &c); }
        s
    }
}

#[derive(Clone, Copy, Debug)] pub struct Section { pub geom: Geom, pub continuous: bool }
pub struct Ctx<'a> {
    pub pkg: &'a mut Package, pub out: &'a mut Out, pub theme: Theme, pub styles: Styles, pub numbering: Numbering,
    pub main_rels: Rels, pub rels: Rels, pub fields: Vec<Field>, pub notes: Vec<NoteRef>, pub outline: Vec<OutlineItem>,
    pub outline_on: bool, pub blocked_edits: Option<std::collections::HashSet<usize>>, pub avail: f64,
    pub tbl: Option<Rc<TblLayer>>, pub depth: u32, pub prefix: Option<(String, String)>, pub counts: BTreeMap<&'static str, usize>,
}
impl Ctx<'_> { pub fn count(&mut self, what: &'static str) { *self.counts.entry(what).or_insert(0) += 1; } }

pub struct Block { pub node: Node, pub weight: usize, pub brk: bool, pub heading: u8, pub sec: usize }
#[derive(Clone, Copy)] pub struct Piece { pub weight: usize, pub brk: bool, pub heading: u8 }

pub fn split(pieces: &[Piece], budget: usize) -> Vec<(usize, usize)> {
    let (mut ranges, mut start, mut j, mut cum) = (Vec::new(), 0, 0, 0usize);
    let good = |i: usize| (1..=2).contains(&pieces[i].heading) || (i > 0 && pieces[i - 1].brk);
    while j < pieces.len() {
        if cum + pieces[j].weight > budget && j > start {
            let min = (budget as f64 * (1.0 - PREFER_TAIL)) as usize;
            let (mut at, mut before, mut i) = (j, cum, j);
            while i > start && before >= min { if good(i) && i < j { at = i; break; } i -= 1; before -= pieces[i].weight; }
            ranges.push((start, at)); start = at; cum = pieces[start..j].iter().map(|p| p.weight).sum(); continue;
        }
        cum += pieces[j].weight; j += 1;
    }
    if start < pieces.len() { ranges.push((start, pieces.len())); }
    ranges
}

fn section_of(sect: X) -> Section {
    let mut g = Geom::DEFAULT;
    if let Some(w) = child(sect, "w", "pgSz").and_then(|sz| xml::twips(attr(sz, "w", "w"))) { g.w = (w / 15.0).clamp(240.0, 2400.0); }
    if let Some(m) = child(sect, "w", "pgMar") {
        let f = |n: &str, d: f64| xml::twips(attr(m, "w", n)).map_or(d, |t| (t / 15.0).clamp(0.0, MAX_MARGIN));
        g.left = f("left", g.left); g.right = f("right", g.right); g.top = f("top", g.top); g.bottom = f("bottom", g.bottom);
    }
    let over = g.left + g.right - g.w * 0.45;
    if over > 0.0 { let k = (g.left + g.right - over) / (g.left + g.right); g.left *= k; g.right *= k; }
    Section { geom: g, continuous: child(sect, "w", "type").and_then(xml::wval) == Some("continuous") }
}

fn pbr() -> Node { Node::el("div").class("pbr") }
pub fn has_content(n: &Node) -> bool {
    matches!(n.kind, "image" | "math") || n.get("text").and_then(|t| t.as_str()).is_some_and(|t| t.chars().any(|c| !c.is_whitespace())) || n.children.iter().any(has_content)
}
fn core_title(pkg: &mut Package) -> String {
    let Some(t) = pkg.text("docProps/core.xml") else { return String::new() };
    roxmltree::Document::parse_with_options(&t, xml::OPTS).ok()
        .and_then(|d| d.descendants().find(|n| n.is_element() && n.tag_name().name() == "title").map(|n| xml::text(n).trim().into())).unwrap_or_default()
}
fn rel_part(rels: &Rels, suffix: &str) -> Option<String> { rels.values().find(|r| !r.external && r.kind.ends_with(suffix)).map(|r| r.target.clone()) }
fn mk_block(node: Node, sec: usize) -> Block { let weight = node.weight(); Block { node, weight, brk: false, heading: 0, sec } }

pub fn render(pkg: &mut Package, out: &mut Out, source: Option<(&std::path::Path, &str)>) -> Result<Value, String> {
    use crate::edit::word;
    let main = pkg.main().to_string();
    let (text, checking, mut readonly) = match source.map(|(path, _)| word::preview_body_pkg(path, pkg)) {
        Some(Ok(text)) => (text, true, None),
        other => (pkg.text(&main).ok_or("找不到文档正文部件")?, false, other.and_then(Result::err)),
    };
    let preview = || roxmltree::Document::parse_with_options(&text, xml::OPTS).map_err(|e| format!("文档正文解析失败: {e}"));
    let (doc, blocked_edits) = if checking {
        match word::editable_body(&text) { Ok((doc, blocked)) => (doc, Some(blocked)), Err(reason) => { readonly = Some(reason); (preview()?, None) } }
    } else { (preview()?, None) };
    let rels = pkg.rels(&main)?;
    let theme = rel_part(&rels, "/theme").and_then(|p| pkg.text(&p)).map(|t| Theme::parse(&t)).unwrap_or_default();
    let styles = Styles::parse(rel_part(&rels, "/styles").and_then(|p| pkg.text(&p)).as_deref(), &theme);
    let numbering = Numbering::parse(rel_part(&rels, "/numbering").and_then(|p| pkg.text(&p)).as_deref(), &theme);
    let title = core_title(pkg);
    let body = child(doc.root_element(), "w", "body").ok_or("文档缺少正文（w:body）")?;

    let (mut sections, mut sect0) = (Vec::new(), None);
    for p in children(body, "w", "p") {
        if let Some(s) = child(p, "w", "pPr").and_then(|pp| child(pp, "w", "sectPr")) { if sect0.is_none() { sect0 = Some(s); } sections.push(section_of(s)); }
    }
    let body_sect = child(body, "w", "sectPr");
    if sect0.is_none() { sect0 = body_sect; }
    sections.push(body_sect.map(section_of).unwrap_or(Section { geom: Geom::DEFAULT, continuous: false }));
    let first_geom = sections[0].geom;

    let mut cx = Ctx {
        pkg, out, theme, styles, numbering, main_rels: rels.clone(), rels, fields: Vec::new(), notes: Vec::new(),
        outline: Vec::new(), outline_on: true, blocked_edits, avail: first_geom.content_width(),
        tbl: None, depth: 0, prefix: None, counts: BTreeMap::new(),
    };
    let (mut blocks, mut sec) = (Vec::<Block>::new(), 0usize);
    for c in elems(body) {
        if is(c, "w", "sectPr") { continue; }
        cx.avail = sections[sec.min(sections.len() - 1)].geom.content_width();
        let (first_h, mut nodes) = (cx.outline.len(), Vec::new());
        cx.block_child(c, &mut nodes);
        let mut headings = cx.outline[first_h..].iter_mut().peekable();
        for (i, node) in nodes.into_iter().enumerate() {
            let brk = node.get("class").and_then(|c| c.as_str()) == Some("pbr");
            if brk && blocks.last().is_none_or(|b| b.brk) { continue; }
            let heading = headings.next_if(|o| o.block == i).map_or(0, |o| { o.block = blocks.len(); o.level });
            let weight = node.weight();
            blocks.push(Block { node, weight, brk, heading, sec });
        }
        if is(c, "w", "p") && child(c, "w", "pPr").and_then(|pp| child(pp, "w", "sectPr")).is_some() { sec += 1; }
    }
    let last_sec = sections.len() - 1;
    for b in &mut blocks { b.sec = b.sec.min(last_sec); }

    let (mut head, mut foot) = (Vec::new(), Vec::new());
    cx.outline_on = false; cx.blocked_edits = None; cx.avail = first_geom.content_width();
    if let Some(s) = sect0 {
        if let Some(nodes) = cx.header_footer(s, "headerReference") {
            let n = nodes.into_iter().fold(Node::el("div").class("hf").prop("wordReason", "header"), Node::child);
            head.push(mk_block(n, 0)); head.push(mk_block(Node::el("div").class("hfr"), 0));
        }
        if let Some(nodes) = cx.header_footer(s, "footerReference") {
            let n = nodes.into_iter().fold(Node::el("div").class("hf").prop("wordReason", "footer"), Node::child);
            foot.push(mk_block(Node::el("div").class("hfr"), last_sec)); foot.push(mk_block(n, last_sec));
        }
    }
    let notes_blocks: Vec<Block> = cx.render_notes().into_iter().map(|c| mk_block(c, last_sec)).collect();
    let hdr_n = head.len();
    let mut all = head; all.extend(blocks); all.extend(notes_blocks); all.extend(foot);
    let pieces: Vec<Piece> = all.iter().map(|b| Piece { weight: b.weight, brk: b.brk, heading: b.heading }).collect();
    let ranges = split(&pieces, PART_BUDGET);

    let mut slots: Vec<Option<Block>> = all.into_iter().map(Some).collect();
    let mut part_nodes = Vec::with_capacity(ranges.len().max(1));
    for (s, e) in &ranges {
        let (mut segs, mut prev_sec): (Vec<(usize, Node)>, Option<usize>) = (Vec::new(), None);
        for slot in &mut slots[*s..*e] {
            let b = slot.take().unwrap();
            if b.brk && segs.is_empty() { continue; }
            let g = sections[b.sec].geom;
            if segs.last().is_none_or(|(ps, _)| !sections[*ps].geom.same(&g)) { segs.push((b.sec, Node::el("div").class(&g.class()))); }
            else if prev_sec.is_some_and(|p| p != b.sec) && !sections[b.sec].continuous && !b.brk { segs.last_mut().unwrap().1.push(pbr()); }
            prev_sec = Some(b.sec); segs.last_mut().unwrap().1.push(b.node);
        }
        for (_, pg) in &mut segs { while pg.children.last().is_some_and(|c| c.get("class").and_then(|c| c.as_str()) == Some("pbr")) { pg.children.pop(); } }
        if segs.is_empty() { segs.push((0, Node::el("div").class(&first_geom.class()).child(Node::el("p").text("\u{00A0}").prop("wordBlank", true)))); }
        let mut root = Node::el("div").class("opv opd");
        for (_, pg) in segs { root.push(pg); }
        part_nodes.push(root);
    }
    if part_nodes.is_empty() {
        part_nodes.push(Node::el("div").class("opv opd").child(Node::el("div").class(&first_geom.class()).child(Node::el("p").text("\u{00A0}").prop("wordBlank", true))));
    }
    let mut parts_meta = Vec::with_capacity(part_nodes.len());
    for i in 0..part_nodes.len() { parts_meta.push(json!({ "file": format!("part-{i}"), "label": (i + 1).to_string() })); }
    if part_nodes.len() == 1 {
        cx.out.write_part("part-0", part_nodes.pop().unwrap())?;
    } else {
        let out_ref: &Out = cx.out;
        let errs: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
        std::thread::scope(|s| {
            for (pi, root) in part_nodes.into_iter().enumerate() {
                let errs = &errs;
                s.spawn(move || { if let Err(e) = out_ref.write_part(&format!("part-{pi}"), root) { if let Ok(mut v) = errs.lock() { v.push(e); } } });
            }
        });
        if let Some(e) = errs.into_inner().ok().and_then(|v| v.into_iter().next()) { return Err(e); }
    }

    let outline: Vec<Value> = cx.outline.iter().take(3000).map(|o| {
        let part = ranges.partition_point(|&(_, end)| end <= hdr_n + o.block);
        json!({ "text": o.text, "level": o.level, "part": part, "key": o.key })
    }).collect();
    let notes: Vec<String> = cx.counts.iter().filter_map(|(&k, &n)| Some(match k {
        "emf" => format!("含 {n} 个无法显示的 EMF/WMF 图片或公式对象"), "img" => format!("含 {n} 个无法显示的图片"),
        "chart" => format!("含 {n} 个图表（以占位符显示）"), "smartart" => format!("含 {n} 个 SmartArt 图形（以占位符显示）"),
        "shape" => format!("含 {n} 个图形/形状（未绘制）"), _ => return None,
    })).collect();
    let mut meta = json!({ "kind": "docx", "title": title, "parts": parts_meta, "outline": outline, "notes": notes });
    if let Some(reason) = readonly { meta["readonlyReason"] = json!(reason); }
    else if let Some((_, revision)) = source { meta["revision"] = json!(revision); }
    Ok(meta)
}

#[cfg(test)] mod tests;
