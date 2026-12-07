//! Worksheet layout (visible rows/cols, merges, borders, overflow, part split) & direct JSON writer.

use super::{eligibility::Reason, numfmt::Format, sheet::{col_letters, Cell, Merge, Sheet, Val, MAX_COLS, MAX_ROWS, NO_XF}, strings::{Run, Strings}, styles::{HAlign, Styles, Xf, BOTTOM, LEFT, RIGHT, TOP}};
use crate::{color::Rgb, css::{self, push_class, push_step, push_u32, Side}};
use std::{collections::HashMap, ops::Range};

const CELL_BUDGET: usize = 3_000_000;
const MAX_FROZEN: usize = 10;
const CELL_PAD: f64 = 6.0;
const NONE: u32 = u32::MAX;
const PART_NODES: usize = 7000;

pub struct Ctx<'a> { pub sheet: &'a Sheet, pub styles: &'a Styles, pub strings: &'a Strings, pub date1904: bool, date_fmt: Format, datetime_fmt: Format }
impl<'a> Ctx<'a> {
    pub fn new(sheet: &'a Sheet, styles: &'a Styles, strings: &'a Strings, date1904: bool) -> Ctx<'a> {
        Ctx { sheet, styles, strings, date1904, date_fmt: super::numfmt::parse("yyyy/m/d"), datetime_fmt: super::numfmt::parse("yyyy/m/d h:mm:ss") }
    }
}
#[inline] fn quant(px: f64) -> f64 { (px / 4.0).round().clamp(1.0, 600.0) * 4.0 }
pub fn width_px(w: f64) -> f64 { (w * 7.0).round() }
fn default_width_px(sh: &Sheet) -> f64 { sh.default_col_w.map_or_else(|| ((sh.base_col_w.unwrap_or(8.0) * 7.0 + 5.0) / 8.0).ceil() * 8.0, |w| width_px(w).max(1.0)) }

pub struct Plan {
    pub vcols: Vec<u32>, vcol_of: Vec<u32>, pub col_px: Vec<f64>, col_units: Vec<u32>, col_xf: Vec<u16>,
    pub all_px: Vec<f64>, pub default_px: f64, pub vrows: Vec<u32>, row_meta: Vec<u32>, row_h: Vec<u16>,
    pub frozen: usize, pub parts: Vec<Range<usize>>, merges: Vec<Merge>, merge_pmax: Vec<u32>,
    links: HashMap<u64, u32>, pub notes: Vec<String>, pub used_rows: u32, pub used_cols: u32,
}
#[inline] fn link_key(row: u32, col: u32) -> u64 { ((row as u64) << 20) | col as u64 }
pub(super) fn row_budget(visible_cols: usize) -> usize { (CELL_BUDGET / visible_cols.max(1)).min(MAX_ROWS as usize) }

impl Plan {
    pub fn build(ctx: &Ctx) -> Plan {
        let (sh, mut last_row, mut max_col) = (ctx.sheet, 0u32, 0usize);
        for row in &sh.rows {
            if let Some(c) = sh.cells_of(row).iter().rev().find(|c| c.val != Val::Empty || ctx.styles.xf(c.xf as usize).visible()) {
                max_col = max_col.max(c.col as usize + 1); last_row = last_row.max(row.r);
            }
        }
        for m in &sh.merges { if m.r0 <= last_row { max_col = max_col.max(m.c1 as usize + 1); } }
        Plan::from_extent(ctx, last_row, max_col)
    }

    pub(super) fn from_extent(ctx: &Ctx, last_row: u32, max_col: usize) -> Plan {
        let (sh, ncols) = (ctx.sheet, max_col.min(MAX_COLS as usize));
        let default_px = default_width_px(sh);
        let (mut all_px, mut hidden, mut xf) = (vec![default_px; ncols], vec![false; ncols], vec![NO_XF; ncols]);
        for d in &sh.cols {
            for c in d.min as usize..=(d.max as usize).min(ncols.saturating_sub(1)) {
                if c >= ncols { break; }
                if let Some(w) = d.width { all_px[c] = width_px(w); }
                hidden[c] = d.hidden || d.width == Some(0.0); xf[c] = d.xf;
            }
        }
        let (mut vcols, mut vcol_of, mut col_px, mut col_units, mut col_xf) = (Vec::new(), vec![NONE; ncols], Vec::new(), Vec::new(), Vec::new());
        for c in 0..ncols {
            if hidden[c] || all_px[c] < 1.0 { all_px[c] = 0.0; continue; }
            vcol_of[c] = vcols.len() as u32; vcols.push(c as u32);
            col_px.push(all_px[c]); col_units.push((quant(all_px[c]) / 4.0) as u32); col_xf.push(xf[c]);
        }
        let (nv, max_rows) = (vcols.len().max(1), row_budget(vcols.len().max(1)));
        let (mut vrows, mut row_meta, mut row_h, mut p, mut cut_at) = (Vec::new(), Vec::new(), Vec::new(), 0usize, None);
        for r in 1..=last_row {
            while p < sh.rows.len() && sh.rows[p].r < r { p += 1; }
            let meta = (p < sh.rows.len() && sh.rows[p].r == r).then(|| sh.rows[p]);
            if meta.is_some_and(|m| m.hidden) { continue; }
            if vrows.len() >= max_rows { cut_at = Some(r); break; }
            let pt = meta.filter(|m| m.ht > 0.0).map_or_else(|| sh.default_row_ht.unwrap_or(0.0), |m| m.ht as f64);
            let n = if pt > 0.0 { ((pt * 4.0 / 3.0) / 2.0).round().clamp(1.0, 300.0) as u16 } else { 0 };
            vrows.push(r); row_meta.push(if meta.is_some() { p as u32 } else { NONE }); row_h.push(if n == 10 { 0 } else { n });
        }
        let (mut notes, used_rows, used_cols) = (Vec::new(), if sh.over_rows > 0 { sh.over_rows } else { last_row }, (max_col as u32).max(sh.over_cols));
        if cut_at.is_some() || sh.over_rows > 0 { notes.push(format!("仅显示前 {} 行（共 {used_rows} 行）", vrows.last().copied().unwrap_or(0))); }
        if sh.over_cols > 0 { notes.push(format!("仅显示前 {} 列（共 {} 列）", MAX_COLS, sh.over_cols)); }

        let rpp = (5000 / nv).clamp(40, 500);
        let mut frozen = vrows.iter().take_while(|&&r| r <= sh.frozen_rows).count().min(MAX_FROZEN);
        if frozen >= vrows.len() || frozen * 2 > rpp { frozen = 0; }
        let row_weight = |i: usize| -> usize {
            let (mut w, m) = (1 + nv, row_meta[i]);
            if m != NONE {
                let (mut plain, mut occupied) = (0, 0);
                for c in sh.cells_of(&sh.rows[m as usize]) {
                    if vcol_of.get(c.col as usize).copied().unwrap_or(NONE) == NONE { continue; }
                    if c.val != Val::Empty { occupied += 1; }
                    match c.val {
                        Val::Rich(ri) => w += 1 + sh.rich.get(ri as usize).map_or(0, Vec::len),
                        Val::Shared(i) => match ctx.strings.rich(i) { Some(rs) => w += 1 + rs.len(), None => plain += 1 },
                        Val::Text(..) => plain += 1, _ => {}
                    }
                }
                w += plain.min(nv - occupied);
            }
            w
        };
        let (mut parts, mut s) = (Vec::new(), 0);
        while s < vrows.len() {
            let (mut e, mut w) = (s, frozen * (2 + nv));
            while e < vrows.len() && e - s < rpp { let rw = row_weight(e); if e > s && w + rw > PART_NODES { break; } w += rw; e += 1; }
            parts.push(s..e); s = e;
        }
        let mut merges: Vec<Merge> = sh.merges.iter().filter(|m| m.r0 <= last_row).copied().collect();
        merges.sort_by_key(|m| (m.r0, m.c0));
        let (mut merge_pmax, mut mx) = (Vec::with_capacity(merges.len()), 0);
        for m in &merges { mx = mx.max(m.r1); merge_pmax.push(mx); }
        let (mut links, mut budget) = (HashMap::new(), 200_000usize);
        for (i, l) in sh.links.iter().enumerate() {
            let r = l.range; let area = (r.r1 - r.r0 + 1) as usize * (r.c1 - r.c0 + 1) as usize;
            if area > budget { continue; } budget -= area;
            for row in r.r0..=r.r1 { for col in r.c0..=r.c1 { links.entry(link_key(row, col)).or_insert(i as u32); } }
        }
        Plan { vcols, vcol_of, col_px, col_units, col_xf, all_px, default_px, vrows, row_meta, row_h, frozen, parts, merges, merge_pmax, links, notes, used_rows, used_cols }
    }

    pub fn label(&self, part: usize) -> String {
        let Some(r) = self.parts.get(part) else { return String::new() };
        let (a, b) = (self.vrows[r.start], self.vrows[r.end - 1]);
        if a == b { a.to_string() } else { format!("{a}–{b}") }
    }

    pub fn render_part(&self, ctx: &Ctx, idx: usize, notes: &[String], extra: &str, no_grid: bool, o: &mut String) {
        o.push_str(r#"{"k":"el","p":{"tag":"div","class":"opv opx"},"c":["#);
        let mut first = true;
        let mut sep = |o: &mut String| { if !first { o.push(','); } first = false; };
        let empty = (self.parts.is_empty() && extra.is_empty()).then_some("此工作表没有可显示的数据");
        for n in notes.iter().map(String::as_str).chain(empty) {
            sep(o); o.push_str(r#"{"k":"el","p":{"tag":"div","class":"xmsg","text":""#); push_text(o, n, false); o.push_str(r#""}}"#);
        }
        if idx < self.parts.len() { sep(o); self.write_table(ctx, idx, no_grid, o); }
        if !extra.is_empty() { sep(o); o.push_str(extra); }
        o.push_str("]}");
    }

    fn write_table(&self, ctx: &Ctx, idx: usize, no_grid: bool, o: &mut String) {
        let (sh, st, nv, range) = (ctx.sheet, ctx.styles, self.vcols.len(), self.parts[idx].clone());
        let mut disp = Vec::with_capacity(range.len() + self.frozen);
        if idx > 0 && self.frozen > 0 { disp.extend((0..self.frozen).map(|vi| (vi, 0u8))); disp.extend(range.clone().map(|vi| (vi, 1u8))); }
        else { disp.extend(range.clone().map(|vi| (vi, 0u8))); }
        let (nd, tail_vi, has_tail) = (disp.len(), range.end, range.end < self.vrows.len());

        let (mut grid, mut cellref) = (vec![NO_XF; (nd + 1) * nv], vec![NONE; nd * nv]);
        for k in 0..=nd {
            let vi = if k < nd { disp[k].0 } else if has_tail { tail_vi } else { break };
            let meta = self.row_meta[vi];
            let (row_xf, cells): (u16, &[Cell]) = if meta == NONE { (NO_XF, &[]) } else { let r = &sh.rows[meta as usize]; (r.xf, sh.cells_of(r)) };
            let row_base = k * nv;
            if row_xf != NO_XF { grid[row_base..row_base + nv].fill(row_xf); }
            else { for ci in 0..nv { grid[row_base + ci] = if self.col_xf[ci] != NO_XF { self.col_xf[ci] } else { 0 }; } }
            for (n, c) in cells.iter().enumerate() {
                let ci = self.vcol_of.get(c.col as usize).copied().unwrap_or(NONE);
                if ci != NONE { grid[row_base + ci as usize] = c.xf; if k < nd { cellref[row_base + ci as usize] = n as u32; } }
            }
        }
        let xf_at = |k: usize, ci: usize| -> &Xf { st.xf(grid[k * nv + ci] as usize) };
        let below_exists = |k: usize| k < nd || (k == nd && has_tail);

        let (mut rs, mut cs, mut real, mut ovr) = (vec![1u16; nd * nv], vec![1u16; nd * nv], vec![0u8; nd * nv], HashMap::<usize, (u32, u32)>::new());
        for seg in if idx > 0 && self.frozen > 0 { vec![0..self.frozen, self.frozen..nd] } else { vec![0..nd] } {
            if seg.is_empty() || self.merges.is_empty() { continue; }
            let sl = &disp[seg.clone()];
            let (min_r, max_r) = (self.vrows[sl[0].0], self.vrows[sl[sl.len() - 1].0]);
            let (a, b) = (self.merge_pmax.partition_point(|&x| x < min_r), self.merges.partition_point(|m| m.r0 <= max_r));
            for m in self.merges.get(a..b.max(a)).unwrap_or(&[]) {
                if m.r1 < min_r { continue; }
                let (k0, k1) = (sl.partition_point(|d| self.vrows[d.0] < m.r0), sl.partition_point(|d| self.vrows[d.0] <= m.r1));
                let (c0, c1) = (self.vcols.partition_point(|&c| c < m.c0), self.vcols.partition_point(|&c| c <= m.c1));
                if k0 >= k1 || c0 >= c1 { continue; }
                let (k0, k1) = (k0 + seg.start, k1 + seg.start);
                let tl = k0 * nv + c0;
                if rs[tl] != 1 || cs[tl] != 1 || (k0..k1).any(|k| (c0..c1).any(|c| rs[k * nv + c] == 0)) { continue; }
                for k in k0..k1 { rs[k * nv + c0..k * nv + c1].fill(0); }
                rs[tl] = (k1 - k0) as u16; cs[tl] = (c1 - c0) as u16;
                real[tl] = if m.r0 < min_r { 1 } else if self.vrows[disp[k0].0] == m.r0 && self.vcols[c0] == m.c0 { 3 } else { ovr.insert(tl, (m.r0, m.c0)); 2 };
            }
        }

        o.push_str(r#"{"k":"el","p":{"tag":"div","class":"xg gt"#); push_u32(o, (nv + 1).clamp(1, 260) as u32);
        if !st.table_class.is_empty() { o.push(' '); o.push_str(&st.table_class); }
        if no_grid { o.push_str(" opxng"); }
        o.push_str(r#""},"c":[{"k":"el","p":{"tag":"div","class":"xc","key":"x"}}"#);
        let mut widths = Vec::with_capacity(nv);
        for (ci, &c) in self.vcols.iter().enumerate() {
            o.push_str(r#",{"k":"el","p":{"tag":"div","class":"xh"#);
            let width = css::width(self.col_px[ci]); if let Some(w) = &width { o.push(' '); o.push_str(w); }
            widths.push(width.or_else(|| css::width(quant(self.col_px[ci]))));
            o.push_str(r#"","key":"h"#); push_u32(o, c + 1); o.push_str(r#"","actions":{"click":"c"},"text":""#); o.push_str(&col_letters(c)); o.push_str(r#""}}"#);
        }

        let (has_links, mut buf, mut cls) = (!self.links.is_empty(), String::with_capacity(64), String::with_capacity(64));
        for k in 0..nd {
            let (vi, row_no, meta, hn) = (disp[k].0, self.vrows[disp[k].0], self.row_meta[disp[k].0], self.row_h[disp[k].0]);
            o.push_str(r#",{"k":"el","p":{"tag":"div","class":"xr"#);
            if hn > 0 { o.push_str(" h"); push_u32(o, hn as u32); }
            o.push_str(r#"","key":"r"#); push_u32(o, row_no); o.push_str(r#"","actions":{"click":"c"},"text":""#); push_u32(o, row_no); o.push_str(r#""}}"#);
            let row = (meta != NONE).then(|| &sh.rows[meta as usize]);
            let (cells, is_fz, mut ci): (&[Cell], bool, usize) = (row.map_or(&[], |r| sh.cells_of(r)), self.frozen > 0 && vi + 1 == self.frozen, 0);
            while ci < nv {
                let g = k * nv + ci;
                if rs[g] == 0 { ci += 1; continue; }
                let ((rspan, cspan), cell, xf) = ((rs[g] as usize, cs[g] as usize), (cellref[g] != NONE).then(|| &cells[cellref[g] as usize]), xf_at(k, ci));
                let val = match real[g] {
                    0 | 3 => cell.map_or(Val::Empty, |c| c.val), 1 => Val::Empty,
                    _ => ovr.get(&g).and_then(|&(r, c)| find_cell(sh, r, c)).map_or(Val::Empty, |c| c.val),
                };
                buf.clear(); let (kind, color, runs) = render_val(ctx, val, xf, &mut buf);

                let can_flow = real[g] == 0 && !xf.wrap && matches!(xf.halign, HAlign::General | HAlign::Left) && xf.borders[RIGHT].is_none();
                let (text_flow, mut extra) = (can_flow && kind == Vk::Text && ci + 1 < nv, 0u32);
                if text_flow {
                    for j in ci + 1..nv {
                        let p = k * nv + j;
                        if rs[p] == 0 || real[p] != 0 || grid[p] != 0 || xf_at(k, j).visible()
                            || (cellref[p] != NONE && cells[cellref[p] as usize].val != Val::Empty)
                            || (has_links && self.links.contains_key(&link_key(row_no, self.vcols[j]))) { break; }
                        extra += self.col_units[j];
                    }
                }
                let clipped = !xf.wrap && kind == Vk::Text && {
                    let need: f64 = match runs { Some(rs) => rs.iter().map(|r| text_width(&r.text, xf.font_px)).sum(), None => text_width(&buf, xf.font_px) };
                    need > (self.col_units[ci..ci + cspan].iter().sum::<u32>() + extra) as f64 * 4.0 - CELL_PAD
                };

                cls.clear(); cls.push_str(&xf.class);
                match (color, &xf.fg) { (Some(c), _) => css::fg_to(&mut cls, c), (None, Some(f)) => push_class(&mut cls, f), _ => {} }
                let eff = match xf.halign {
                    HAlign::General => match kind { Vk::Num => { push_class(&mut cls, "ar"); HAlign::Right } Vk::Bool | Vk::Err => { push_class(&mut cls, "ac"); HAlign::Center } _ => HAlign::Left },
                    a => a,
                };
                match eff { HAlign::Left => if let Some(i) = &xf.ind_left { push_class(&mut cls, i); }, HAlign::Right => if let Some(i) = &xf.ind_right { push_class(&mut cls, i); }, _ => {} }
                let ((kr, cr), edge_r) = ((k + rspan - 1, ci + cspan - 1), xf_at(k, ci + cspan - 1));
                match edge_r.borders[RIGHT].or_else(|| (cr + 1 < nv).then(|| xf_at(k, cr + 1).borders[LEFT]).flatten()) {
                    Some(b) => css::border(&mut cls, Side::Right, b),
                    None if !no_grid && (edge_r.fill || (cr + 1 < nv && xf_at(k, cr + 1).fill)) => push_class(&mut cls, css::no_border(Side::Right)),
                    None => {}
                }
                let (edge_b, below) = (xf_at(kr, ci), below_exists(kr + 1));
                match edge_b.borders[BOTTOM].or_else(|| below.then(|| xf_at(kr + 1, ci).borders[TOP]).flatten()) {
                    Some(b) => css::border(&mut cls, Side::Bottom, b),
                    None if !no_grid && (edge_b.fill || (below && xf_at(kr + 1, ci).fill)) => push_class(&mut cls, css::no_border(Side::Bottom)),
                    None => {}
                }
                if ci == 0 { if let Some(b) = xf.borders[LEFT] { css::border(&mut cls, Side::Left, b); } }
                if k == 0 { if let Some(b) = xf.borders[TOP] { css::border(&mut cls, Side::Top, b); } }
                if cspan == 1 { if let Some(w) = &widths[ci] { push_class(&mut cls, w); } }
                else { css::width_to(&mut cls, self.col_units[ci..ci + cspan].iter().sum::<u32>() as f64 * 4.0); push_step(&mut cls, "gs", cspan.min(260) as u32); }
                if rspan > 1 { push_step(&mut cls, "gr", rspan.min(500) as u32); } else if hn > 0 { push_step(&mut cls, "h", hn as u32); }
                if is_fz { push_class(&mut cls, "fz"); }
                let link = (has_links && real[g] != 1).then(|| self.links.get(&link_key(row_no, self.vcols[ci]))).flatten();
                if link.is_some() { push_class(&mut cls, "lnk"); }

                o.push_str(r#",{"k":"el","p":{"tag":"div","class":""#); o.push_str(cls.trim_start());
                o.push_str(r#"","key":""#); push_u32(o, row_no); o.push(':'); push_u32(o, self.vcols[ci] + 1);
                o.push_str(r#"","actions":{"click":"c","dblclick":"edit-cell"}"#);
                if sh.readonly.is_none() {
                    let col = self.vcols[ci];
                    let why = if real[g] != 0 { Reason::Merge } else {
                        match sh.ranges.at(row_no, col) {
                            Reason::None => match cell {
                                Some(c) if c.reason != Reason::None => c.reason,
                                _ if grid[g] as usize >= st.xfs.len() => Reason::Special,
                                Some(Cell { val: Val::Shared(id), .. }) => ctx.strings.reason(*id),
                                Some(_) => Reason::None, None => sh.gap_reason(row, col),
                            },
                            reason => reason,
                        }
                    };
                    if let Some(s) = why.text() { o.push_str(r#","readonlyReason":""#); o.push_str(s); o.push('"'); }
                }
                let styled = grid[g] != 0 || xf.visible() || link.is_some();
                let flow = match (can_flow, text_flow, styled) {
                    (false, _, _) => Some("fixed"), (_, true, true) => Some("styled-text"), (_, true, false) => Some("text"),
                    (_, _, true) => Some("styled"), _ if val != Val::Empty && buf.is_empty() && runs.is_none() => Some("value"), _ => None,
                };
                if let Some(flow) = flow { o.push_str(r#","attrs":{"data-flow":""#); o.push_str(flow); o.push_str(r#""}"#); }
                if extra == 0 && !buf.is_empty() { o.push_str(r#","text":""#); push_text(o, &buf, xf.wrap); o.push('"'); }
                if clipped { o.push_str(r#","title":""#); match runs { Some(rs) => for r in rs { push_text(o, &r.text, true); }, None => push_text(o, &buf, true) } o.push('"'); }
                if let Some(&li) = link { o.push_str(r#","href":""#); push_text(o, &sh.links[li as usize].url, true); o.push('"'); }
                o.push('}');
                if extra != 0 || runs.is_some() {
                    o.push_str(r#","c":[{"k":"el","p":{"tag":"span""#);
                    if extra != 0 {
                        o.push_str(r#","class":"xp"#);
                        for (shift, pfx) in [(0, " xa"), (6, " xb"), (12, " xd")] { let n = (extra >> shift) & 63; if n != 0 { o.push_str(pfx); push_u32(o, n); } }
                        o.push('"');
                    }
                }
                if let Some(runs) = runs {
                    o.push_str(r#"},"c":["#);
                    for (ri, r) in runs.iter().enumerate() {
                        if ri != 0 { o.push(','); }
                        o.push_str(r#"{"k":"el","p":{"tag":"span""#);
                        if !r.class.is_empty() { o.push_str(r#","class":""#); o.push_str(&r.class); o.push('"'); }
                        o.push_str(r#","text":""#); push_text(o, &r.text, xf.wrap); o.push_str(r#""}}"#);
                    }
                    o.push_str("]}]");
                } else if extra != 0 { o.push_str(r#","text":""#); push_text(o, &buf, false); o.push_str(r#""}}]"#); }
                o.push('}'); ci += cspan;
            }
        }
        o.push_str("]}");
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)] enum Vk { Empty, Text, Num, Bool, Err }

fn render_val<'a>(ctx: &'a Ctx, val: Val, xf: &Xf, buf: &mut String) -> (Vk, Option<Rgb>, Option<&'a [Run]>) {
    let fmt = &ctx.styles.formats[xf.fmt.min(ctx.styles.formats.len() - 1)];
    let text = |s: &str, buf: &mut String| {
        let color = if !fmt.is_general() && fmt.has_text_section() { fmt.text(s, buf) } else { buf.push_str(s); None };
        (if buf.is_empty() { Vk::Empty } else { Vk::Text }, color, None)
    };
    match val {
        Val::Empty | Val::UncachedFormula => (Vk::Empty, None, None),
        Val::Num(v) => (Vk::Num, fmt.number(v, ctx.date1904, buf), None),
        Val::Date(v) => (Vk::Num, (if fmt.is_date() { fmt } else if v.fract() != 0.0 { &ctx.datetime_fmt } else { &ctx.date_fmt }).number(v, ctx.date1904, buf), None),
        Val::Shared(i) => match ctx.strings.rich(i) { Some(runs) => (Vk::Text, None, Some(runs)), None => text(ctx.strings.get(i).unwrap_or(""), buf) },
        Val::Text(o, l) => text(ctx.sheet.str_at(o, l), buf),
        Val::Rich(i) => ctx.sheet.rich.get(i as usize).map_or((Vk::Empty, None, None), |runs| (Vk::Text, None, Some(runs.as_slice()))),
        Val::Bool(b) => { buf.push_str(if b { "TRUE" } else { "FALSE" }); (Vk::Bool, None, None) }
        Val::Err(o, l) => { buf.push_str(ctx.sheet.str_at(o, l)); (Vk::Err, None, None) }
    }
}
fn find_cell(sh: &Sheet, row: u32, col: u32) -> Option<&Cell> {
    let cells = sh.cells_of(&sh.rows[sh.rows.binary_search_by_key(&row, |r| r.r).ok()?]);
    Some(&cells[cells.binary_search_by_key(&(col as u16), |c| c.col).ok()?])
}
fn is_wide(c: char) -> bool { matches!(c as u32, 0x1100..=0x115F|0x2E80..=0xA4CF|0xAC00..=0xD7A3|0xF900..=0xFAFF|0xFE30..=0xFE6F|0xFF00..=0xFF60|0xFFE0..=0xFFE6|0x20000..=0x3FFFD) }
fn text_width(s: &str, font_px: f64) -> f64 {
    (if s.is_ascii() { s.bytes().filter(|&b| b != b'\n').count() as f64 } else { s.chars().map(|c| if is_wide(c) { 2.0 } else if c == '\n' { 0.0 } else { 1.0 }).sum::<f64>() }) * font_px * 0.55
}
fn push_text(out: &mut String, s: &str, keep_nl: bool) {
    let (b, mut start, mut i) = (s.as_bytes(), 0, 0);
    while i < b.len() {
        let (rep, step) = match b[i] {
            b'"' => ("\\\"", 1), b'\\' => ("\\\\", 1), b'\n' => (if keep_nl { "\\n" } else { "" }, 1), b'\t' => ("\\t", 1), b'\r' | 0..=0x1f => ("", 1),
            0xE2 if i + 2 < b.len() && b[i + 1] == 0x80 && (b[i + 2] == 0xA8 || b[i + 2] == 0xA9) => (if b[i + 2] == 0xA8 { "\\u2028" } else { "\\u2029" }, 3),
            _ => { i += 1; continue; }
        };
        out.push_str(&s[start..i]); out.push_str(rep); i += step; start = i;
    }
    out.push_str(&s[start..]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{color::Theme, pkg::Rels, xlsx::{sheet::{self, MAX_COLS}, styles::ColorCtx}};
    use serde_json::Value;

    const STYLES: &str = r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><numFmts count="1"><numFmt numFmtId="164" formatCode="[Red]0.0"/></numFmts><fonts count="2"><font><sz val="11"/><name val="Calibri"/></font><font><b/><sz val="11"/><color rgb="FF0000FF"/></font></fonts><fills count="3"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor rgb="FFFFFF00"/></patternFill></fill></fills><borders count="3"><border><left/><right/><top/><bottom/></border><border><left style="thin"/><right style="thin"/><top style="thin"/><bottom style="thin"/></border><border><left/><right style="medium"><color rgb="FFFF0000"/></right><top/><bottom/></border></borders><cellXfs count="8"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/><xf numFmtId="0" fontId="1" fillId="0" borderId="0"/><xf numFmtId="0" fontId="0" fillId="2" borderId="0"/><xf numFmtId="0" fontId="0" fillId="0" borderId="1"/><xf numFmtId="164" fontId="1" fillId="0" borderId="0"/><xf numFmtId="14" fontId="0" fillId="0" borderId="0"/><xf numFmtId="0" fontId="0" fillId="0" borderId="2"/><xf numFmtId="0" fontId="0" fillId="0" borderId="0" applyAlignment="1"><alignment wrapText="1" horizontal="right"/></xf></cellXfs></styleSheet>"#;
    struct Fx { sheet: Sheet, styles: Styles, strings: Strings }
    fn fx(sheet_xml: &str, sst: &str) -> Fx { let t = Theme::default(); let styles = Styles::parse(Some(STYLES), &t); let c = ColorCtx { theme: &t, indexed: &styles.indexed }; Fx { sheet: sheet::parse(sheet_xml.as_bytes(), &c, &Rels::new(), false), strings: Strings::parse(sst.as_bytes(), &c), styles } }
    fn ws(body: &str) -> String { format!(r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">{body}</worksheet>"#) }
    fn render(f: &Fx, part: usize) -> Value { let ctx = Ctx::new(&f.sheet, &f.styles, &f.strings, false); let mut j = String::new(); Plan::build(&ctx).render_part(&ctx, part, &[], "", f.sheet.no_grid, &mut j); serde_json::from_str(&j).expect("valid json") }
    fn plan_of(f: &Fx) -> Plan { Plan::build(&Ctx::new(&f.sheet, &f.styles, &f.strings, false)) }
    fn tag(v: &Value) -> &str { v["p"]["tag"].as_str().unwrap_or("") }
    fn class(v: &Value) -> &str { v["p"]["class"].as_str().unwrap_or("") }
    fn has(v: &Value, c: &str) -> bool { class(v).split(' ').any(|x| x == c) }
    fn text(v: &Value) -> &str { v["p"]["text"].as_str().unwrap_or("") }
    fn key(v: &Value) -> &str { v["p"]["key"].as_str().unwrap_or("") }
    fn grid(v: &Value) -> &Value { v["c"].as_array().unwrap().iter().find(|c| has(c, "xg")).unwrap() }
    fn rows(v: &Value) -> Vec<Vec<&Value>> { let mut out: Vec<Vec<&Value>> = Vec::new(); for (i, c) in grid(v)["c"].as_array().unwrap().iter().enumerate() { if i == 0 || has(c, "xr") { out.push(Vec::new()); } out.last_mut().unwrap().push(c); } out }
    fn cells<'a>(row: &[&'a Value]) -> Vec<&'a Value> { row[1..].to_vec() }

    #[test] fn grid_shape_keys_and_actions() {
        let v = render(&fx(&ws(r#"<sheetData><row r="1"><c r="A1" t="s"><v>0</v></c></row></sheetData>"#), r#"<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><si><t>a"q"\b</t></si></sst>"#), 0);
        let (r, click) = (rows(&v), serde_json::json!({"click": "c"}));
        assert_eq!((&v["p"]["class"], tag(grid(&v)), class(grid(&v)), r[0][0].clone()), (&serde_json::json!("opv opx"), "div", "xg gt2 ffh", crate::node::Node::el("div").class("xc").prop("key", "x").into_value()));
        assert_eq!((class(r[0][1]), key(r[0][1]), text(r[0][1]), &r[0][1]["p"]["actions"], class(r[1][0]), key(r[1][0]), text(r[1][0]), &r[1][0]["p"]["actions"]), ("xh w16", "h1", "A", &click, "xr", "r1", "1", &click));
        assert_eq!(*r[1][1], crate::node::Node::el("div").class("w16").prop("key", "1:1").prop("actions", serde_json::json!({"click":"c","dblclick":"edit-cell"})).text("a\"q\"\\b").into_value());
        let s = v.to_string(); for bad in ["\"table\"","\"td\"","\"th\"","\"tr\"","colspan","rowspan"] { assert!(!s.contains(bad)); }
    }
    #[test] fn edit_reasons_follow_source_cells_and_ranges_not_display_values() {
        let v = render(&fx(&ws(r#"<dimension ref="B1:P4"/><sheetData><row r="1"><c r="A1"><v>7</v></c><c r="B1" s="5"><v>45000</v></c><c r="C1" t="s"><v>0</v></c><c r="D1" t="inlineStr"><is><r><t>unstyled run</t></r></is></c><c r="E1" t="b"><v>1</v></c><c r="F1" t="d"><v>2024-01-01</v></c><c r="G1" t="e"><v>#REF!</v></c><c r="H1" vm="1"><v>9</v></c><c r="I1"><f t="array" ref="$I$1:$J$2">B1+1</f><v>6</v></c><c r="K1"><f t="shared" ref="K1:L1" si="0">1</f><v>1</v></c><c r="L1"><f t="shared" si="0"/></c><c r="P1"><v>1</v></c></row><row r="2" spans="2:15"/><row r="4"><c r="P4"><v>4</v></c></row></sheetData><mergeCells><mergeCell ref="M1:N1"/></mergeCells><hyperlinks><hyperlink ref="O1" location="Sheet2!A1"/></hyperlinks><dataValidations><dataValidation sqref="B2 D2:E2"/></dataValidations><extLst><x:dataValidation xmlns:x="urn:ext"><x:sqref>F2 G2</x:sqref></x:dataValidation></extLst>"#), r#"<sst><si><r><t>flat but not plain</t></r></si></sst>"#), 0);
        let why = |k: &str| &grid(&v)["c"].as_array().unwrap().iter().find(|n| n["p"]["key"] == k).unwrap()["p"]["readonlyReason"];
        for k in ["1:1","1:2","2:3"] { assert!(why(k).is_null(), "{k}"); }
        for (k, r) in [("1:3",Reason::Rich),("1:4",Reason::Rich),("1:5",Reason::Bool),("1:6",Reason::Date),("1:7",Reason::Error),("1:8",Reason::Special),("1:9",Reason::Formula),("2:10",Reason::Formula),("1:11",Reason::Formula),("1:12",Reason::Formula),("1:13",Reason::Merge),("1:15",Reason::Link),("2:2",Reason::Validation),("2:4",Reason::Validation),("2:5",Reason::Validation),("2:6",Reason::Validation),("2:7",Reason::Validation),("2:1",Reason::Gap),("2:16",Reason::Gap),("3:2",Reason::Gap)] { assert_eq!(why(k).as_str(), r.text(), "{k}"); }
    }
    #[test] fn header_letters_widths_and_row_numbers() {
        let f = fx(&ws(r#"<sheetFormatPr defaultColWidth="9.140625"/><cols><col min="2" max="2" width="20" customWidth="1"/><col min="3" max="3" hidden="1" width="9"/></cols><sheetData><row r="2"><c r="A2"><v>1</v></c><c r="D2"><v>2</v></c></row><row r="4" hidden="1"><c r="A4"><v>9</v></c></row><row r="5" ht="30" customHeight="1"><c r="A5"><v>3</v></c></row></sheetData>"#), "<sst/>");
        let v = render(&f, 0); let r = rows(&v);
        assert!(class(grid(&v)) == "xg gt4 ffh" && r[0].iter().map(|c| text(c)).collect::<Vec<_>>() == ["","A","B","D"] && r[0].iter().map(|c| key(c)).collect::<Vec<_>>() == ["x","h1","h2","h4"] && (class(r[0][1]), class(r[0][2])) == ("xh w16","xh w35") && r[1..].iter().map(|row| text(row[0])).collect::<Vec<_>>() == ["1","2","3","5"] && cells(&r[1]).len() == 3 && key(cells(&r[2])[2]) == "2:4" && has(r[4][0], "h20") && has(cells(&r[4])[0], "h20") && has(cells(&r[1])[1], "w35") && has(cells(&r[1])[2], "w16") && f.sheet.rows.len() == 3);
    }
    #[test] fn values_alignment_and_formats() {
        let v = render(&fx(&ws(r#"<sheetData><row r="1"><c r="A1"><v>1234.5</v></c><c r="B1" t="b"><v>1</v></c><c r="C1" t="e"><v>#N/A</v></c><c r="D1" t="s"><v>0</v></c><c r="E1" s="4"><v>-2.25</v></c><c r="F1" s="5"><v>45000</v></c><c r="G1" s="1" t="s"><v>0</v></c></row></sheetData>"#), r#"<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><si><t>文本</t></si></sst>"#), 0);
        let c = cells(&rows(&v)[1]);
        assert!((text(c[0]),has(c[0],"ar"),text(c[1]),has(c[1],"ac"),text(c[2]),has(c[2],"ac"),text(c[3])) == ("1234.5",true,"TRUE",true,"#N/A",true,"文本") && !has(c[3],"ar") && !has(c[3],"ac") && text(c[4]) == "-2.3" && has(c[4],"c700") && !has(c[4],"c007") && text(c[5]) == "2023/3/15" && has(c[5],"ar") && has(c[6],"b") && has(c[6],"c007"));
    }
    #[test] fn fill_hides_gridlines_and_borders_are_normalised() {
        let v = render(&fx(&ws(r#"<sheetData><row r="1"><c r="A1" s="3"><v>1</v></c><c r="B1" s="6"><v>2</v></c><c r="C1" s="2"><v>3</v></c><c r="D1"><v>4</v></c></row><row r="2"><c r="A2"><v>5</v></c><c r="B2" s="3"><v>6</v></c></row></sheetData>"#), "<sst/>"), 0);
        let r = rows(&v); let (c1, c2) = (cells(&r[1]), cells(&r[2]));
        for k in ["br1","bb1","bl1","bt1"] { assert!(has(c1[0], k)); }
        assert!(has(c1[1],"br2") && has(c1[1],"bcr300") && has(c1[1],"bb1") && !has(c1[1],"bl1") && !has(c1[1],"bt1") && has(c1[2],"brn") && has(c1[2],"bbn") && !has(c1[3],"brn") && has(c2[0],"br1") && !has(c2[0],"bt1") && !has(c2[0],"bl1") && has(c2[1],"br1") && has(c2[1],"bb1"));
    }
    #[test] fn no_gridlines_class_goes_on_the_grid() {
        let v = render(&fx(&ws(r#"<sheetViews><sheetView showGridLines="0"/></sheetViews><sheetData><row r="1"><c r="A1" s="2"><v>1</v></c></row></sheetData>"#), "<sst/>"), 0);
        let c = cells(&rows(&v)[1]);
        assert!(v["p"]["class"] == "opv opx" && class(grid(&v)) == "xg gt2 ffh opxng" && !has(c[0],"brn") && !has(c[0],"bbn"));
    }
    #[test] fn merges_become_span_classes_and_omit_covered_cells() {
        let v = render(&fx(&ws(r#"<cols><col min="5" max="5" hidden="1"/></cols><sheetData><row r="1" ht="30" customHeight="1"><c r="A1" s="3" t="s"><v>0</v></c><c r="B1" s="3"/><c r="C1" t="s"><v>0</v></c></row><row r="2"><c r="A2" s="3"/><c r="B2" s="3"/><c r="E2"><v>5</v></c><c r="F2"><v>6</v></c></row><row r="3"><c r="A3"><v>7</v></c><c r="B3"><v>8</v></c></row></sheetData><mergeCells count="3"><mergeCell ref="A1:B2"/><mergeCell ref="C1:C3"/><mergeCell ref="E2:F2"/></mergeCells>"#), r#"<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><si><t>m</t></si></sst>"#), 0);
        let r = rows(&v); let (c1, c2, c3) = (cells(&r[1]), cells(&r[2]), cells(&r[3]));
        assert_eq!((r[0].len(), class(grid(&v)), c1.len()), (6, "xg gt6 ffh", 4));
        for k in ["gs2","gr2","w32","br1","bb1","bl1","bt1"] { assert!(has(c1[0], k)); }
        assert!(!class(c1[0]).split(' ').any(|c| c.starts_with('h')) && (text(c1[0]),key(c1[0])) == ("m","1:1") && has(c1[1],"gr3") && has(c1[1],"w16") && !class(c1[1]).contains("gs") && key(c1[1]) == "1:3" && has(c1[2],"h20") && c2.len() == 2 && text(c2[1]) == "5" && !class(c2[1]).contains("gs") && !class(c2[1]).contains("gr") && key(c2[1]) == "2:6" && c3.len() == 4 && text(c3[0]) == "7");
    }
    #[test] fn text_overflow_spills_into_empty_cells() {
        let long = "x".repeat(40);
        let v = render(&fx(&ws(r#"<sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1"/><c r="C1"/><c r="D1" t="s"><v>1</v></c><c r="E1" t="s"><v>1</v></c></row><row r="2"><c r="A2" t="s"><v>0</v></c><c r="B2" s="2"/><c r="C2" t="s"><v>1</v></c></row><row r="3"><c r="A3" s="7" t="s"><v>0</v></c><c r="B3"/><c r="C3"><v>1</v></c></row><row r="4"><c r="A4" t="s"><v>1</v></c><c r="B4"><f t="shared" ref="B4:B5" si="0">E4</f><v>1</v></c><c r="E4"><v>1</v></c></row><row r="5"><c r="A5" t="s"><v>0</v></c><c r="B5"><f t="shared" si="0"/></c></row><row r="6"><c r="A6" t="s"><v>0</v></c><c r="B6" s="1"/></row></sheetData>"#), &format!(r#"<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><si><t>{long}</t></si><si><t>短</t></si></sst>"#)), 0);
        let r = rows(&v); let (c1, c2, c3, c4, c5, c6) = (cells(&r[1]), cells(&r[2]), cells(&r[3]), cells(&r[4]), cells(&r[5]), cells(&r[6]));
        assert_eq!(c1.len(), 5);
        for (i, cell) in c1.iter().enumerate() { assert!(key(cell) == format!("1:{}", i + 1) && has(cell, "w16") && !class(cell).contains("gs") && cell["p"]["actions"]["dblclick"] == "edit-cell"); }
        assert!(text(&c1[0]["c"][0]) == long && has(&c1[0]["c"][0],"xp") && has(&c1[0]["c"][0],"xa32") && c1[0]["p"]["title"] == long.as_str() && c1[1]["c"].is_null() && text(c1[1]).is_empty() && text(c2[0]) == long && c2[0]["c"].is_null() && c2[1]["p"]["attrs"]["data-flow"] == "styled" && text(c3[0]) == long && has(c3[0],"ww") && c3[0]["c"].is_null() && text(c4[0]) == "短" && c4[0]["p"].get("title").is_none() && text(c5[0]) == long && c5[0]["c"].is_null() && text(c5[1]).is_empty() && c5[1]["c"].is_null() && c5[1]["p"]["attrs"]["data-flow"] == "value" && text(c6[0]) == long && c6[0]["c"].is_null());
    }
    #[test] fn rich_paint_stops_at_a_blank_merge_and_keeps_run_formatting() {
        let v = render(&fx(&ws(r#"<sheetData><row r="1"><c r="A1" t="s"><v>0</v></c></row></sheetData><mergeCells><mergeCell ref="C1:D1"/></mergeCells>"#), r#"<sst><si><r><rPr><b/></rPr><t>Long bold title</t></r><r><t> and its suffix</t></r></si></sst>"#), 0);
        let c = cells(&rows(&v)[1]); let paint = &c[0]["c"][0];
        assert!(c.iter().map(|n| key(n)).collect::<Vec<_>>() == ["1:1","1:2","1:3"] && has(c[2],"gs2") && has(paint,"xp") && has(paint,"xa16") && has(&paint["c"][0],"b") && text(&paint["c"][1]) == " and its suffix");
    }
    #[test] fn rich_text_runs_share_one_span() {
        let v = render(&fx(&ws(r#"<sheetData><row r="1"><c r="A1" t="s"><v>0</v></c></row></sheetData>"#), r#"<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><si><r><rPr><b/><color rgb="FFFF0000"/></rPr><t>Hot</t></r><r><t> day</t></r></si></sst>"#), 0);
        let cell = cells(&rows(&v)[1])[0]; let wrap = cell["c"].as_array().unwrap(); let spans = wrap[0]["c"].as_array().unwrap();
        assert!(cell["p"].get("text").is_none() && wrap.len() == 1 && tag(&wrap[0]) == "span" && spans.len() == 2 && (text(&spans[0]),class(&spans[0]),text(&spans[1]),class(&spans[1])) == ("Hot","b c700"," day",""));
    }
    #[test] fn newlines_follow_wrap() {
        let v = render(&fx(&ws(r#"<sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" s="7" t="s"><v>0</v></c></row></sheetData>"#), "<sst xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><si><t xml:space=\"preserve\">a\nb</t></si></sst>"), 0);
        let c = cells(&rows(&v)[1]); assert!(text(c[0]) == "ab" && text(c[1]) == "a\nb" && has(c[1],"ww") && has(c[1],"ar"));
    }
    fn big_sheet(nrows: u32, ncols: u32, frozen: u32) -> Fx {
        let mut body = if frozen > 0 { format!(r#"<sheetViews><sheetView><pane ySplit="{frozen}" state="frozen"/></sheetView></sheetViews><sheetData>"#) } else { "<sheetData>".into() };
        for r in 1..=nrows { body.push_str(&format!(r#"<row r="{r}">"#)); for c in 0..ncols { body.push_str(&format!(r#"<c r="{}{r}"><v>{}</v></c>"#, col_letters(c), r * 1000 + c)); } body.push_str("</row>"); }
        body.push_str("</sheetData>"); fx(&ws(&body), "<sst/>")
    }
    #[test] fn parts_split_by_rows_and_repeat_frozen_rows() {
        let f = big_sheet(1000, 10, 2); let plan = plan_of(&f);
        assert_eq!((plan.parts.len(), plan.label(0), plan.label(1), plan.frozen), (2, "1–500".into(), "501–1000".into(), 2));
        let (v0, v1) = (render(&f, 0), render(&f, 1)); let (r0, r1) = (rows(&v0), rows(&v1));
        assert!((r0.len(), r1.len()) == (501, 503) && r1[1..5].iter().map(|row| text(row[0])).collect::<Vec<_>>() == ["1","2","501","502"] && key(cells(&r1[3])[0]) == "501:1" && key(cells(&r1[1])[0]) == "1:1" && has(cells(&r1[2])[0],"fz") && !has(cells(&r1[1])[0],"fz") && has(cells(&r0[2])[0],"fz") && v0.to_string().matches(r#""k":"el""#).count() <= PART_NODES);
    }
    #[test] fn wide_sheets_get_fewer_rows_per_part() {
        let p = plan_of(&big_sheet(300, 100, 0)); assert_eq!((p.vcols.len(), p.parts[0].len(), p.parts.len()), (100, 50, 6));
        let p = plan_of(&big_sheet(100, 300, 0)); assert!(p.vcols.len() == MAX_COLS as usize && p.parts[0].len() == PART_NODES / (MAX_COLS as usize + 1) && p.notes.iter().any(|n| n.contains("256 列")));
    }
    #[test] fn merge_continues_across_part_boundaries() {
        let mut body = String::from("<sheetData>");
        for r in 1..=60 { body.push_str(&format!(r#"<row r="{r}">"#)); for c in 0..100 { body.push_str(&format!(r#"<c r="{}{r}"><v>1</v></c>"#, col_letters(c))); } body.push_str("</row>"); }
        body.push_str(r#"</sheetData><mergeCells count="1"><mergeCell ref="A49:A52"/></mergeCells>"#);
        let f = fx(&ws(&body), "<sst/>"); let (p0, p1) = (render(&f, 0), render(&f, 1)); let (r0, r1) = (rows(&p0), rows(&p1)); let (c0, c1) = (cells(&r0[49]), cells(&r1[1]));
        assert!(has(c0[0],"gr2") && (text(c0[0]),key(c0[0])) == ("1","49:1") && c0[0]["p"]["readonlyReason"] == "合并单元格仅供预览" && cells(&r0[50]).len() == 99 && has(c1[0],"gr2") && (text(c1[0]),key(c1[0])) == ("","51:1") && c1[0]["p"]["readonlyReason"] == "合并单元格仅供预览" && c1.len() == 100 && cells(&r1[2]).len() == 99);
    }
    #[test] fn row_and_column_styles_fill_absent_cells() {
        let v = render(&fx(&ws(r#"<cols><col min="2" max="2" width="9" style="2"/></cols><sheetData><row r="1"><c r="A1"><v>1</v></c><c r="C1"><v>1</v></c></row><row r="2" s="3" customFormat="1"><c r="A2"><v>1</v></c><c r="C2"><v>1</v></c></row></sheetData>"#), "<sst/>"), 0);
        let r = rows(&v); assert!(has(cells(&r[1])[1],"k770") && has(cells(&r[2])[1],"bb1") && has(cells(&r[2])[1],"br1"));
    }
    #[test] fn hyperlinks_carry_href() {
        let (theme, mut rels) = (Theme::default(), Rels::new());
        let styles = Styles::parse(Some(STYLES), &theme); let ctx = ColorCtx { theme: &theme, indexed: &styles.indexed };
        rels.insert("rId1".into(), crate::pkg::Rel { kind: "hyperlink".into(), target: "https://example.com/x".into(), external: true });
        let sheet = sheet::parse(ws(r#"<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><v>2</v></c></row></sheetData><hyperlinks><hyperlink ref="A1" r:id="rId1" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"/></hyperlinks>"#).as_bytes(), &ctx, &rels, false);
        let strings = Strings::default(); let c = Ctx::new(&sheet, &styles, &strings, false); let mut json = String::new();
        Plan::build(&c).render_part(&c, 0, &[], "", false, &mut json);
        let v: Value = serde_json::from_str(&json).unwrap(); let td = cells(&rows(&v)[1]);
        assert!(td[0]["p"]["href"] == "https://example.com/x" && has(td[0],"lnk") && td[1]["p"].get("href").is_none());
    }
    #[test] fn notes_and_extra_nodes() {
        let f = fx(&ws(r#"<sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData>"#), "<sst/>");
        let ctx = Ctx::new(&f.sheet, &f.styles, &f.strings, false); let mut json = String::new();
        Plan::build(&ctx).render_part(&ctx, 0, &["仅显示前 200 行（共 300 行）".into()], r#"{"k":"el","p":{"tag":"div","class":"xs"}}"#, false, &mut json);
        let v: Value = serde_json::from_str(&json).unwrap(); let kids = v["c"].as_array().unwrap();
        assert!(class(&kids[0]) == "xmsg" && has(&kids[1],"xg") && class(&kids[2]) == "xs");
    }
    #[test] fn sheet_without_cells_has_no_parts() { assert!(plan_of(&fx(&ws("<sheetData/>"), "<sst/>")).parts.is_empty()); }
    #[test] fn push_text_escapes() {
        let mut s = String::new(); push_text(&mut s, "a\"b\\c\nd\te\r\u{1}f\u{2028}", false); assert_eq!(s, "a\\\"b\\\\cd\\tef\\u2028");
        s.clear(); push_text(&mut s, "x\ny", true); assert_eq!(s, "x\\ny");
    }
    #[test] fn widths_and_overflow_estimate() {
        assert_eq!((width_px(9.140625), width_px(20.0), quant(63.0)), (64.0, 140.0, 64.0));
        assert!((text_width("abcd", 10.0) - 22.0).abs() < 1e-9 && (text_width("中文", 10.0) - 22.0).abs() < 1e-9);
    }
}
