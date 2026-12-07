//! Streamed worksheet XML parser (quick-xml) into compact row-major storage.

use super::{eligibility::{Ranges, Reason, EDIT_XML_LIMIT, INVALID, PROTECTED, SPECIAL_SHEET, TOO_BIG}, numfmt, strings::{self, Run}, styles::ColorCtx};
use crate::pkg::Rels;
use quick_xml::{events::{BytesStart, Event}, Reader};

pub const MAX_ROWS: u32 = 100_000;
pub const MAX_COLS: u32 = 256;
pub const NO_XF: u16 = u16::MAX;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Val { Empty, UncachedFormula, Num(f64), Date(f64), Shared(u32), Text(u32, u32), Rich(u32), Bool(bool), Err(u32, u32) }
#[derive(Clone, Copy, Debug)] pub struct Cell { pub col: u16, pub xf: u16, pub val: Val, pub(super) reason: Reason }
#[derive(Clone, Copy, Debug)] pub struct Row { pub r: u32, pub start: u32, pub end: u32, pub ht: f32, pub hidden: bool, pub xf: u16, pub(super) gap_cols: (u16, u16) }
#[derive(Clone, Debug)] pub struct ColDef { pub min: u32, pub max: u32, pub width: Option<f64>, pub hidden: bool, pub xf: u16 }
#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub struct Merge { pub r0: u32, pub c0: u32, pub r1: u32, pub c1: u32 }
impl Merge { pub(super) fn contains(self, row: u32, col: u32) -> bool { (self.r0..=self.r1).contains(&row) && (self.c0..=self.c1).contains(&col) } }
#[derive(Clone, Debug)] pub struct Link { pub range: Merge, pub url: String }

#[derive(Default)]
pub struct Sheet {
    pub rows: Vec<Row>, pub cells: Vec<Cell>, pub arena: String, pub rich: Vec<Vec<Run>>,
    pub cols: Vec<ColDef>, pub merges: Vec<Merge>, pub links: Vec<Link>,
    pub default_col_w: Option<f64>, pub base_col_w: Option<f64>, pub default_row_ht: Option<f64>,
    pub frozen_rows: u32, pub no_grid: bool, pub over_rows: u32, pub over_cols: u32, pub has_cf: bool,
    pub drawing_rid: Option<String>, pub(super) readonly: Option<&'static str>, pub(super) has_formulas: bool,
    pub(super) legacy: bool, pub(super) ranges: Ranges, dimension: Option<Merge>, used: Option<Merge>,
}
impl Sheet {
    fn restrict(&mut self, r: Merge, why: Reason) { if self.readonly.is_none() { self.ranges.add(r, why); } }
    pub(super) fn gap_reason(&self, row: Option<&Row>, col: u32) -> Reason {
        if self.legacy { return Reason::LegacyGap; }
        if row.is_some_and(|r| (r.gap_cols.0..=r.gap_cols.1).contains(&(col as u16)) && self.dimension.or(self.used).is_some_and(|d| d.contains(r.r, col))) { Reason::None } else { Reason::Gap }
    }
    pub fn cells_of(&self, row: &Row) -> &[Cell] { &self.cells[row.start as usize..row.end as usize] }
    pub fn str_at(&self, off: u32, len: u32) -> &str { self.arena.get(off as usize..(off + len) as usize).unwrap_or("") }
    pub(super) fn put(&mut self, s: &str) -> (u32, u32) { let off = self.arena.len() as u32; self.arena.push_str(s); (off, s.len() as u32) }
}

pub fn col_index(letters: &[u8]) -> Option<u32> {
    if letters.is_empty() || letters.len() > 3 { return None; }
    let mut n = 0u32;
    for b in letters { if !b.is_ascii_alphabetic() { return None; } n = n * 26 + (b.to_ascii_uppercase() - b'A') as u32 + 1; }
    Some(n - 1)
}
pub fn col_letters(mut i: u32) -> String {
    let (mut b, mut p) = ([0u8; 3], 3);
    loop { p -= 1; b[p] = b'A' + (i % 26) as u8; if i < 26 { break; } i = i / 26 - 1; }
    String::from_utf8(b[p..].to_vec()).unwrap_or_default()
}
#[inline] fn fast_u32(b: &[u8]) -> Option<u32> {
    if b.is_empty() || b.len() > 9 { return None; }
    let mut n = 0u32; for &c in b { if !c.is_ascii_digit() { return None; } n = n * 10 + (c - b'0') as u32; } Some(n)
}
pub fn parse_ref(b: &[u8]) -> Option<(u32, u32)> {
    let b = b.strip_prefix(b"$").unwrap_or(b);
    let split = b.iter().position(|c| !c.is_ascii_alphabetic())?;
    let col = col_index(&b[..split])?;
    let digits = b[split..].strip_prefix(b"$").unwrap_or(&b[split..]);
    if digits.starts_with(b"0") { return None; }
    let row = fast_u32(digits)?;
    (row > 0 && row <= 1_048_576 && col < 16_384).then_some((row, col))
}
fn parse_range(s: &str) -> Option<Merge> {
    let (a, b) = s.split_once(':').unwrap_or((s, s));
    let ((r0, c0), (r1, c1)) = (parse_ref(a.trim().as_bytes())?, parse_ref(b.trim().as_bytes())?);
    Some(Merge { r0: r0.min(r1), c0: c0.min(c1), r1: r0.max(r1), c1: c0.max(c1) })
}
fn range_attr(e: &BytesStart, attr: &[u8]) -> Option<Merge> {
    e.attributes().flatten().find(|a| a.key.as_ref() == attr).and_then(|a| a.unescape_value().ok().and_then(|s| parse_range(&s)))
}
#[inline] fn pnum<T: std::str::FromStr>(b: &[u8]) -> Option<T> { std::str::from_utf8(b).ok()?.trim().parse().ok() }
#[inline] fn truthy(b: &[u8]) -> bool { matches!(b, b"1" | b"true") }

pub fn parse_iso(s: &str, date1904: bool) -> Option<f64> {
    let s = s.trim();
    let (date, time) = match s.split_once(['T', ' ']) { Some((d, t)) => (d, Some(t)), None if s.contains(':') => ("", Some(s)), None => (s, None) };
    let mut serial = 0.0;
    if !date.is_empty() {
        let mut it = date.splitn(3, '-');
        let (y, m, d): (i64, i64, i64) = (it.next()?.parse().ok()?, it.next()?.parse().ok()?, it.next()?.parse().ok()?);
        if !(1..=12).contains(&m) || !(1..=31).contains(&d) { return None; }
        serial = numfmt::serial_from_ymd(y, m, d, date1904);
    }
    if let Some(t) = time {
        let mut it = t.trim_end_matches('Z').split(['+', '-']).next().unwrap_or("").split(':');
        let (h, m, sec): (f64, f64, f64) = (it.next()?.parse().ok()?, it.next().map_or(Some(0.0), |x| x.parse().ok())?, it.next().map_or(Some(0.0), |x| x.parse().ok())?);
        serial += (h * 3600.0 + m * 60.0 + sec) / 86400.0;
    }
    Some(serial)
}

#[derive(Clone, Copy, PartialEq)] enum T { N, S, Str, B, E, D, Inline }
struct CellSt { col: u32, xf: u16, t: T, formula: bool, inline: Option<strings::Si>, reason: Reason, value_child: bool, shared_without_ref: bool }
struct RowSt { row: Row, keep: bool, unsorted: bool }
struct Parser<'c, 'r> {
    sh: Sheet, ctx: &'c ColorCtx<'c>, rels: &'r Rels, date1904: bool, row: Option<RowSt>, cell: Option<CellSt>,
    last_row: u32, next_col: u32, in_v: bool, in_f: bool, v: String, f: String, seen_view: bool, validation: bool, got_sqref: bool,
}

pub fn parse(bytes: &[u8], ctx: &ColorCtx, rels: &Rels, date1904: bool) -> Sheet {
    let mut p = Parser { sh: Sheet::default(), ctx, rels, date1904, row: None, cell: None, last_row: 0, next_col: 0, in_v: false, in_f: false, v: String::with_capacity(64), f: String::with_capacity(64), seen_view: false, validation: false, got_sqref: false };
    let mut r = Reader::from_reader(bytes);
    if bytes.len() > EDIT_XML_LIMIT { p.sh.readonly = Some(TOO_BIG); }
    if rels.values().any(|r| !r.external && ["/pivotTable", "/queryTable", "/table"].iter().any(|s| r.kind.ends_with(s))) { p.sh.readonly = Some(SPECIAL_SHEET); }
    loop {
        match r.read_event() {
            Ok(Event::Start(e)) => p.start(&mut r, &e, false),
            Ok(Event::Empty(e)) => p.start(&mut r, &e, true),
            Ok(Event::End(e)) => p.end(e.local_name().as_ref()),
            Ok(Event::Text(t)) => {
                if p.in_v {
                    if !t.contains(&b'&') { if let Ok(s) = std::str::from_utf8(&t) { p.v.push_str(s); } else { p.v.push_str(&String::from_utf8_lossy(&t)); } }
                    else { match t.unescape() { Ok(s) => p.v.push_str(&s), Err(_) => p.v.push_str(&String::from_utf8_lossy(&t)) } }
                } else if p.in_f && p.f.len() < 4096 { match t.unescape() { Ok(s) => p.f.push_str(&s), Err(_) => p.f.push_str(&String::from_utf8_lossy(&t)) } }
                else if !p.in_f && p.cell.is_some() && !t.iter().all(u8::is_ascii_whitespace) { p.cell.as_mut().unwrap().reason = Reason::Special; }
            }
            Ok(Event::CData(t)) => if p.in_v { p.v.push_str(&String::from_utf8_lossy(&t)); } else if p.in_f && p.f.len() < 4096 { p.f.push_str(&String::from_utf8_lossy(&t)); },
            Ok(Event::Comment(_) | Event::PI(_)) if p.cell.is_some() => p.cell.as_mut().unwrap().reason = Reason::Special,
            Ok(Event::Eof) => break, Err(_) => { p.sh.readonly = Some(INVALID); break; } _ => {}
        }
    }
    p.finish_row(); p.sh.ranges.finish(); p.sh
}

impl Parser<'_, '_> {
    fn validation_refs(&mut self, s: &str) {
        self.got_sqref = true; if self.sh.readonly.is_some() { return; }
        for addr in s.split_ascii_whitespace() { match parse_range(addr) { Some(m) => self.sh.ranges.add(m, Reason::Validation), None => self.sh.readonly = Some(INVALID) } }
    }
    fn start(&mut self, r: &mut Reader<&[u8]>, e: &BytesStart, empty: bool) {
        match e.local_name().as_ref() {
            b"dimension" => { self.sh.dimension = range_attr(e, b"ref"); if self.sh.dimension.is_none() { self.sh.readonly = Some(INVALID); } }
            b"sheetProtection" | b"protectedRanges" => self.sh.readonly = Some(PROTECTED),
            b"AlternateContent" | b"tableParts" | b"pivotTableParts" | b"dynamicArrayProperties" | b"scenarios" => self.sh.readonly = Some(SPECIAL_SHEET),
            b"dataValidation" => {
                self.validation = !empty; self.got_sqref = false;
                for a in e.attributes().flatten().filter(|a| a.key.as_ref() == b"sqref") { if let Ok(s) = a.unescape_value() { self.validation_refs(&s); } }
                if empty && !self.got_sqref { self.sh.readonly = Some(INVALID); }
            }
            b"sqref" if self.validation && !empty => if let Ok(s) = r.read_text(e.name()) { self.validation_refs(&s); },
            b"row" => {
                self.finish_row();
                let (mut row, mut custom_fmt, mut s, mut row_addr) = (Row { r: self.last_row + 1, start: self.sh.cells.len() as u32, end: 0, ht: 0.0, hidden: false, xf: NO_XF, gap_cols: (0, u16::MAX) }, false, NO_XF, false);
                for a in e.attributes().with_checks(false).flatten() {
                    let v = a.value.as_ref();
                    match a.key.local_name().as_ref() {
                        b"r" => if let Some(n) = fast_u32(v).or_else(|| pnum(v)) { row.r = n; row_addr = n > self.last_row && n <= 1_048_576; },
                        b"ht" => row.ht = pnum(v).unwrap_or(0.0), b"hidden" => row.hidden = truthy(v), b"customFormat" => custom_fmt = truthy(v),
                        b"spans" => row.gap_cols = std::str::from_utf8(v).ok().and_then(|s| s.split_once(':')).and_then(|(a, b)| Some((a.parse::<u16>().ok()?.checked_sub(1)?, b.parse::<u16>().ok()?.checked_sub(1)?))).unwrap_or((1, 0)),
                        b"s" => s = fast_u32(v).or_else(|| pnum(v)).map_or(NO_XF, |n| n.min(NO_XF as u32 - 1) as u16), _ => {}
                    }
                }
                if !row_addr { self.sh.readonly = Some(INVALID); } if custom_fmt { row.xf = s; }
                self.last_row = row.r; self.next_col = 0; self.row = Some(RowSt { keep: row.r <= MAX_ROWS, row, unsorted: false });
                if empty { self.finish_row(); }
            }
            b"c" => {
                let (mut c, mut cell_addr) = (CellSt { col: self.next_col, xf: 0, t: T::N, formula: false, inline: None, reason: Reason::None, value_child: false, shared_without_ref: false }, false);
                for a in e.attributes().with_checks(false).flatten() {
                    let v = a.value.as_ref();
                    match a.key.as_ref() {
                        b"r" => if let Some((row, col)) = parse_ref(v) { cell_addr = row == self.last_row && col >= self.next_col; c.col = col; },
                        b"s" => c.xf = fast_u32(v).or_else(|| pnum(v)).map_or(0, |n| n.min(NO_XF as u32 - 1) as u16),
                        b"t" => c.t = match v { b"s" => T::S, b"str" => T::Str, b"b" => T::B, b"e" => T::E, b"d" => T::D, b"inlineStr" => T::Inline, b"n" => T::N, _ => { c.reason = Reason::Special; T::N } },
                        b"xmlns" => {} k if k.starts_with(b"xmlns:") => {} _ => c.reason = Reason::Special,
                    }
                }
                if !cell_addr { self.sh.restrict(Merge { r0: self.last_row, r1: self.last_row, c0: 0, c1: MAX_COLS - 1 }, Reason::Special); }
                self.next_col = c.col + 1; self.v.clear(); self.f.clear(); self.cell = Some(c);
                if empty { self.finish_cell(); }
            }
            b"v" if self.cell.is_some() => { let c = self.cell.as_mut().unwrap(); if c.value_child || c.t == T::Inline || strings::has_attrs(e) { c.reason = Reason::Special; } c.value_child = true; self.in_v = !empty; }
            b"f" => if let Some(c) = &mut self.cell {
                c.formula = true; self.sh.has_formulas = true; let (mut kind, mut has_ref) = (None, false);
                for a in e.attributes().flatten() {
                    match a.key.as_ref() {
                        b"ref" => { has_ref = true; match a.unescape_value().ok().and_then(|s| parse_range(&s)) { Some(m) => self.sh.restrict(m, Reason::Formula), None => self.sh.readonly = Some(INVALID) } }
                        b"t" => kind = Some(a.value), _ => {}
                    }
                }
                if !has_ref && matches!(kind.as_deref(), Some(b"array" | b"dataTable")) { self.sh.readonly = Reason::Formula.text(); }
                c.shared_without_ref = !has_ref && kind.as_deref() == Some(b"shared"); self.in_f = !empty;
            },
            b"is" if self.cell.is_some() => {
                let c = self.cell.as_mut().unwrap(); if c.value_child || c.t != T::Inline || strings::has_attrs(e) { c.reason = Reason::Special; } c.value_child = true;
                if !empty { let si = strings::read_si(r, self.ctx, b"is"); if si.reason != Reason::None { c.reason = si.reason; } c.inline = Some(si); }
            }
            b"sheetFormatPr" => {
                let (mut custom, mut ht) = (false, None);
                for a in e.attributes().with_checks(false).flatten() {
                    let v = a.value.as_ref();
                    match a.key.local_name().as_ref() { b"defaultColWidth" => self.sh.default_col_w = pnum(v), b"baseColWidth" => self.sh.base_col_w = pnum(v), b"defaultRowHeight" => ht = pnum(v), b"customHeight" => custom = truthy(v), _ => {} }
                }
                if custom { self.sh.default_row_ht = ht; }
            }
            b"sheetView" if !self.seen_view => { self.seen_view = true; for a in e.attributes().with_checks(false).flatten() { if a.key.local_name().as_ref() == b"showGridLines" && !truthy(a.value.as_ref()) { self.sh.no_grid = true; } } }
            b"pane" if self.sh.frozen_rows == 0 => {
                let (mut y, mut frozen) = (0.0f64, false);
                for a in e.attributes().with_checks(false).flatten() { match a.key.local_name().as_ref() { b"ySplit" => y = pnum(a.value.as_ref()).unwrap_or(0.0), b"state" => frozen = a.value.as_ref().starts_with(b"frozen"), _ => {} } }
                if frozen && y >= 1.0 { self.sh.frozen_rows = y as u32; }
            }
            b"col" => {
                let mut d = ColDef { min: 0, max: 0, width: None, hidden: false, xf: NO_XF };
                for a in e.attributes().with_checks(false).flatten() {
                    let v = a.value.as_ref();
                    match a.key.local_name().as_ref() { b"min" => d.min = pnum::<u32>(v).unwrap_or(1).max(1) - 1, b"max" => d.max = pnum::<u32>(v).unwrap_or(1).max(1) - 1, b"width" => d.width = pnum(v), b"hidden" => d.hidden = truthy(v), b"style" => d.xf = pnum::<u32>(v).map_or(NO_XF, |n| n.min(NO_XF as u32 - 1) as u16), _ => {} }
                }
                if d.max >= d.min && self.sh.cols.len() < 20_000 { self.sh.cols.push(d); }
            }
            b"mergeCell" => match range_attr(e, b"ref") { Some(m) if self.sh.merges.len() < 200_000 => self.sh.merges.push(m), Some(m) => self.sh.restrict(m, Reason::Merge), None => self.sh.readonly = Some(INVALID) },
            b"conditionalFormatting" => self.sh.has_cf = true,
            b"drawing" => for a in e.attributes().with_checks(false).flatten() { if a.key.local_name().as_ref() == b"id" { self.sh.drawing_rid = Some(String::from_utf8_lossy(a.value.as_ref()).into_owned()); } },
            b"hyperlink" => {
                let (mut range, mut rid) = (None, None);
                for a in e.attributes().with_checks(false).flatten() { match a.key.local_name().as_ref() { b"ref" => range = std::str::from_utf8(a.value.as_ref()).ok().and_then(parse_range), b"id" => rid = Some(String::from_utf8_lossy(a.value.as_ref()).into_owned()), _ => {} } }
                if let Some(m) = range { self.sh.restrict(m, Reason::Link); } else { self.sh.readonly = Some(INVALID); }
                if let (Some(range), Some(rid)) = (range, rid) { if let Some(rel) = self.rels.get(&rid).filter(|r| r.external && self.sh.links.len() < 100_000) { self.sh.links.push(Link { range, url: rel.target.clone() }); } }
            }
            _ if self.cell.is_some() => self.cell.as_mut().unwrap().reason = Reason::Special, _ => {}
        }
    }
    fn end(&mut self, name: &[u8]) { match name { b"v" => self.in_v = false, b"f" => self.in_f = false, b"dataValidation" => { if !self.got_sqref { self.sh.readonly = Some(INVALID); } self.validation = false; } b"c" => self.finish_cell(), b"row" => self.finish_row(), _ => {} } }

    fn finish_cell(&mut self) {
        self.in_v = false; self.in_f = false;
        let (Some(c), Some(row)) = (self.cell.take(), &self.row) else { return };
        let r = row.row.r;
        if c.shared_without_ref && !self.f.is_empty() { self.sh.readonly = Reason::Formula.text(); }
        if self.sh.dimension.is_none() { let b = self.sh.used.get_or_insert(Merge { r0: r, r1: r, c0: c.col, c1: c.col }); b.r0 = b.r0.min(r); b.r1 = b.r1.max(r); b.c0 = b.c0.min(c.col); b.c1 = b.c1.max(c.col); }
        if r > MAX_ROWS || c.col >= MAX_COLS {
            if c.inline.is_some() || !self.v.trim().is_empty() || c.formula { if r > MAX_ROWS { self.sh.over_rows = self.sh.over_rows.max(r); } if c.col >= MAX_COLS { self.sh.over_cols = self.sh.over_cols.max(c.col + 1); } }
            return;
        }
        let (gap_cols, raw_ok) = (row.row.gap_cols, self.v.is_empty() || self.v.trim().len() == self.v.len());
        let val = match self.make_val(&c) { Val::Empty if c.formula => Val::UncachedFormula, val => val };
        let reason = if c.formula { Reason::Formula } else if c.reason != Reason::None { c.reason } else {
            match c.t { T::B => Reason::Bool, T::D => Reason::Date, T::E => Reason::Error, T::Str => Reason::Special, T::N if !raw_ok || !matches!(val, Val::Empty | Val::Num(_)) => Reason::Special, T::S if !raw_ok || !matches!(val, Val::Shared(_)) => Reason::Special, _ => Reason::None }
        };
        if c.xf == 0 && val == Val::Empty && reason == Reason::None && (gap_cols.0..=gap_cols.1).contains(&(c.col as u16)) && self.sh.dimension.is_none_or(|d| d.contains(r, c.col)) { return; }
        let col = c.col as u16;
        if let Some(row) = &mut self.row { if self.sh.cells.len() as u32 > row.row.start && self.sh.cells.last().is_some_and(|l| l.col >= col) { row.unsorted = true; } }
        self.sh.cells.push(Cell { col, xf: c.xf, val, reason });
    }
    fn make_val(&mut self, c: &CellSt) -> Val {
        if c.t == T::Inline {
            if let Some(si) = &c.inline {
                if !si.runs.is_empty() { self.sh.rich.push(si.runs.clone()); return Val::Rich(self.sh.rich.len() as u32 - 1); }
                if si.text.is_empty() { return Val::Empty; }
                let (o, l) = self.sh.put(&si.text); return Val::Text(o, l);
            }
        }
        let t = self.v.trim();
        if t.is_empty() { let f = self.f.trim(); return if !f.is_empty() { let (o, l) = self.sh.put(&format!("={f}")); Val::Text(o, l) } else { Val::Empty }; }
        match c.t {
            T::S => fast_u32(t.as_bytes()).or_else(|| t.parse().ok()).map_or(Val::Empty, Val::Shared),
            T::B => Val::Bool(t == "1" || t.eq_ignore_ascii_case("true")),
            T::E => { let (o, l) = self.sh.put(t); Val::Err(o, l) }
            T::Str | T::Inline => { let s = strings::unescape_x(self.v.clone()); let (o, l) = self.sh.put(&s); Val::Text(o, l) }
            T::D => parse_iso(t, self.date1904).map_or_else(|| { let (o, l) = self.sh.put(t); Val::Text(o, l) }, Val::Date),
            T::N => match t.parse::<f64>() { Ok(n) if n.is_finite() => Val::Num(n), _ => { let (o, l) = self.sh.put(t); Val::Text(o, l) } },
        }
    }
    fn finish_row(&mut self) {
        let Some(mut st) = self.row.take() else { return }; if !st.keep { return; }
        let start = st.row.start as usize;
        if st.unsorted {
            let tail = &mut self.sh.cells[start..]; tail.sort_by_key(|c| c.col); let mut w = 0;
            for i in 0..tail.len() { if i + 1 < tail.len() && tail[i].col == tail[i + 1].col { continue; } tail[w] = tail[i]; w += 1; }
            self.sh.cells.truncate(start + w);
        }
        st.row.end = self.sh.cells.len() as u32;
        if self.sh.rows.last().is_some_and(|l| l.r >= st.row.r) { self.sh.cells.truncate(start); return; }
        self.sh.rows.push(st.row);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{color::Theme, pkg::Rel};
    fn parse_xml(xml: &str, rels: &Rels) -> Sheet { let t = Theme::default(); parse(xml.as_bytes(), &ColorCtx { theme: &t, indexed: &[] }, rels, false) }
    #[test] fn refs_and_letters() {
        assert_eq!((parse_ref(b"A1"),parse_ref(b"AA10"),parse_ref(b"XFD1048576"),parse_ref(b"A0"),parse_ref(b"11")), (Some((1,0)),Some((10,26)),Some((1048576,16383)),None,None));
        for (i, s) in [(0,"A"),(25,"Z"),(26,"AA"),(27,"AB"),(701,"ZZ"),(702,"AAA")] { assert_eq!(col_letters(i), s); }
        for i in [0,1,25,26,51,52,255,701,702,16383] { assert_eq!(col_index(col_letters(i).as_bytes()), Some(i)); }
        assert_eq!((parse_range("B2:C4"), parse_range("C4:B2")), (Some(Merge{r0:2,c0:1,r1:4,c1:2}), Some(Merge{r0:2,c0:1,r1:4,c1:2})));
    }
    #[test] fn iso_dates() { assert_eq!((parse_iso("2023-03-15",false),parse_iso("2023-03-15T12:00:00Z",false),parse_iso("06:00:00",false),parse_iso("1904-01-01",true),parse_iso("garbage",false)), (Some(45000.0),Some(45000.5),Some(0.25),Some(0.0),None)); }
    #[test] fn rows_cells_and_metadata() {
        let mut rels = Rels::new(); rels.insert("rId1".into(), Rel { kind: "hyperlink".into(), target: "https://example.com/a?b=1&c=2".into(), external: true });
        let sh = parse_xml(r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheetViews><sheetView showGridLines="0"><pane ySplit="2" state="frozen" topLeftCell="A3"/></sheetView></sheetViews><sheetFormatPr defaultRowHeight="18" customHeight="1" defaultColWidth="10.5"/><cols><col min="1" max="2" width="12.7" customWidth="1"/><col min="4" max="4" hidden="1" width="9" style="3"/></cols><sheetData><row r="1" ht="30" customHeight="1"><c r="A1" s="2" t="s"><v>5</v></c><c r="B1"><v>3.5</v></c><c r="C1" t="b"><v>1</v></c></row><row r="3" hidden="1" s="4" customFormat="1"><c r="A3" t="str"><f>A1&amp;B1</f><v>x &amp; y</v></c><c r="B3" t="e"><v>#DIV/0!</v></c></row><row r="4"><c r="A4"><f>SUM(A1:A3)</f><v></v></c><c r="B4" t="inlineStr"><is><t>inline</t></is></c><c r="C4" s="1"/><c r="D4" t="d"><v>2023-03-15</v></c></row><row r="5"><c r="E5" t="inlineStr"><is><r><rPr><b/></rPr><t>B</t></r><r><t>x</t></r></is></c><c r="B5"/><c r="A5"><v>6</v></c><c r="A5" t="n"><v>7</v></c></row></sheetData><mergeCells count="1"><mergeCell ref="A1:B2"/></mergeCells><conditionalFormatting sqref="A1"><cfRule type="expression"/></conditionalFormatting><hyperlinks><hyperlink ref="A4" r:id="rId1"/><hyperlink ref="B4" location="Sheet2!A1"/></hyperlinks><drawing r:id="rId9"/></worksheet>"#, &rels);
        assert!(sh.no_grid && sh.frozen_rows == 2 && sh.default_row_ht == Some(18.0) && sh.default_col_w == Some(10.5) && sh.cols.len() == 2 && (sh.cols[0].min,sh.cols[0].max,sh.cols[0].width) == (0,1,Some(12.7)) && sh.cols[1].hidden && sh.cols[1].xf == 3 && sh.has_cf && sh.drawing_rid.as_deref() == Some("rId9") && sh.merges == vec![Merge{r0:1,c0:0,r1:2,c1:1}] && sh.links.len() == 1 && sh.links[0].url == "https://example.com/a?b=1&c=2" && sh.links[0].range == Merge{r0:4,c0:0,r1:4,c1:0} && sh.rows.len() == 4);
        let (r1, r3) = (sh.rows[0], sh.rows[1]); let (c1, c3, c4, c5) = (sh.cells_of(&r1), sh.cells_of(&r3), sh.cells_of(&sh.rows[2]), sh.cells_of(&sh.rows[3]));
        assert_eq!((r1.r,r1.ht,r1.hidden,r1.xf,c1.len(),c1[0].col,c1[0].xf,c1[0].val,c1[1].val,c1[2].val), (1,30.0,false,NO_XF,3,0,2,Val::Shared(5),Val::Num(3.5),Val::Bool(true)));
        let (Val::Text(o1,l1),Val::Err(o2,l2),Val::Text(o3,l3),Val::Text(o4,l4),Val::Rich(ri)) = (c3[0].val,c3[1].val,c4[0].val,c4[1].val,c5[1].val) else { panic!() };
        assert!(r3.hidden && r3.xf == 4 && sh.str_at(o1,l1) == "x & y" && sh.str_at(o2,l2) == "#DIV/0!" && sh.str_at(o3,l3) == "=SUM(A1:A3)" && sh.str_at(o4,l4) == "inline" && (c4[2].col,c4[2].xf,c4[2].val,c4[3].val) == (2,1,Val::Empty,Val::Date(45000.0)) && c5.len() == 2 && c5[0].col == 0 && c5[0].val == Val::Num(7.0) && c5[1].col == 4 && sh.rich[ri as usize][0].text == "B" && sh.rich[ri as usize][0].class == "b");
    }
    #[test] fn uncached_shared_formula_keeps_its_address_but_only_the_anchor_has_text() {
        let sh = parse_xml(r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1"><f t="shared" ref="A1:B1" si="0">C1*2</f></c><c r="B1"><f t="shared" si="0"/></c></row></sheetData></worksheet>"#, &Rels::new());
        let c = sh.cells_of(&sh.rows[0]); let Val::Text(o, l) = c[0].val else { panic!() };
        assert!((c[1].col, c[1].val) == (1, Val::UncachedFormula) && sh.str_at(o, l) == "=C1*2");
    }
    #[test] fn caps_rows_and_columns() {
        let sh = parse_xml(r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="IW1"><v>1</v></c><c r="A1"><v>2</v></c></row><row r="100001"><c r="A100001"><v>1</v></c></row><row r="100002"><c r="B100002"><v>1</v></c></row></sheetData></worksheet>"#, &Rels::new());
        assert_eq!((sh.rows.len(), sh.cells.len(), sh.over_rows, sh.over_cols), (1, 1, 100_002, 257));
    }
    #[test] fn prefixed_namespace() {
        let sh = parse_xml(r#"<x:worksheet xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><x:sheetData><x:row r="2"><x:c r="B2" t="s"><x:v>1</x:v></x:c></x:row></x:sheetData></x:worksheet>"#, &Rels::new());
        assert_eq!((sh.rows[0].r, sh.cells[0].col, sh.cells[0].val), (2, 1, Val::Shared(1)));
    }
}
