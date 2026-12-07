//! Excel number formats (zh-CN locale): numbers, dates, fractions and text.

use crate::{color::{self, Rgb}, css::{push_u32, push_u64}};
use std::fmt::Write;

pub fn builtin(id: u32) -> Option<&'static str> {
    Some(match id {
        0 => "General", 1 => "0", 2 => "0.00", 3 => "#,##0", 4 => "#,##0.00",
        5 => "\"¥\"#,##0_);\\(\"¥\"#,##0\\)", 6 => "\"¥\"#,##0_);[Red]\\(\"¥\"#,##0\\)",
        7 => "\"¥\"#,##0.00_);\\(\"¥\"#,##0.00\\)", 8 => "\"¥\"#,##0.00_);[Red]\\(\"¥\"#,##0.00\\)",
        9 => "0%", 10 => "0.00%", 11 => "0.00E+00", 12 => "# ?/?", 13 => "# ??/??",
        14 => "yyyy/m/d", 15 => "d-mmm-yy", 16 => "d-mmm", 17 => "mmm-yy",
        18 => "h:mm AM/PM", 19 => "h:mm:ss AM/PM", 20 => "h:mm", 21 => "h:mm:ss", 22 => "yyyy/m/d h:mm",
        27 | 36 | 50 | 52 | 57 => "yyyy\"年\"m\"月\"", 28 | 29 | 51 | 53 | 54 | 58 => "m\"月\"d\"日\"",
        30 => "m-d-yy", 31 => "yyyy\"年\"m\"月\"d\"日\"", 32 => "h\"时\"mm\"分\"", 33 => "h\"时\"mm\"分\"ss\"秒\"",
        34 | 55 => "上午/下午h\"时\"mm\"分\"", 35 | 56 => "上午/下午h\"时\"mm\"分\"ss\"秒\"",
        37 => "#,##0_);(#,##0)", 38 => "#,##0_);[Red](#,##0)", 39 => "#,##0.00_);(#,##0.00)", 40 => "#,##0.00_);[Red](#,##0.00)",
        41 => "_(* #,##0_);_(* \\(#,##0\\);_(* \"-\"_);_(@_)", 42 => "_(\"¥\"* #,##0_);_(\"¥\"* \\(#,##0\\);_(\"¥\"* \"-\"_);_(@_)",
        43 => "_(* #,##0.00_);_(* \\(#,##0.00\\);_(* \"-\"??_);_(@_)", 44 => "_(\"¥\"* #,##0.00_);_(\"¥\"* \\(#,##0.00\\);_(\"¥\"* \"-\"??_);_(@_)",
        45 => "mm:ss", 46 => "[h]:mm:ss", 47 => "mm:ss.0", 48 => "##0.0E+0", 49 => "@", _ => return None,
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)] enum Cmp { Lt, Le, Gt, Ge, Eq, Ne }
#[derive(Clone, Copy, PartialEq, Debug)] struct Cond { cmp: Cmp, val: f64 }
impl Cond {
    fn test(self, v: f64) -> bool { match self.cmp { Cmp::Lt => v < self.val, Cmp::Le => v <= self.val, Cmp::Gt => v > self.val, Cmp::Ge => v >= self.val, Cmp::Eq => v == self.val, Cmp::Ne => v != self.val } }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)] struct Ampm { short: bool, lower: bool, cn: bool }
#[derive(Clone, PartialEq, Debug)]
enum Tok { Lit(String), Digit(u8), Point, Comma, Percent, Exp(bool), Slash, Text, General, Year(u8), Month(u8), Min(u8), Day(u8), Hour(u8), Sec(u8), Frac(u8), Ampm(Ampm), Elapsed(u8, u8), CnWeek(u8) }
#[derive(Clone, Copy, PartialEq, Eq, Debug)] enum Kind { Number, Date, Text }
#[derive(Clone, Debug, Default)] struct FracInfo { slash: usize, num_start: usize, num_ph: usize, den_ph: usize, fixed_den: Option<u32> }
#[derive(Clone, Debug, Default)] struct NumInfo { point: Option<usize>, exp: Option<usize>, n_int: usize, n_frac: usize, int_has_hash: bool, thousands: bool, scale: i32, pct: i32, exp_digits: usize, frac: Option<FracInfo> }
#[derive(Clone, Debug)] struct Section { cond: Option<Cond>, color: Option<Rgb>, toks: Vec<Tok>, kind: Kind, num: NumInfo, hour12: bool, frac_digits: u8, zh: bool }
#[derive(Clone, Debug)] pub struct Format { sections: Vec<Section>, general: bool }

impl Format {
    pub fn general() -> Format { parse("General") }
    pub fn is_general(&self) -> bool { self.general }
    pub fn is_date(&self) -> bool { self.sections.first().is_some_and(|s| s.kind == Kind::Date) }
    pub fn has_text_section(&self) -> bool { self.text_section().is_some() }
    fn text_section(&self) -> Option<&Section> { if self.sections.len() >= 4 { self.sections.get(3) } else { self.sections.iter().find(|s| s.kind == Kind::Text) } }

    fn pick(&self, v: f64) -> (usize, bool) {
        let n = self.sections.len().min(3);
        for i in 0..n {
            let s = &self.sections[i];
            let ok = match s.cond { Some(c) => c.test(v), None => i + 1 == n || (if i == 0 { if n == 2 { v >= 0.0 } else { v > 0.0 } } else { v < 0.0 }) };
            if ok { return (i, v < 0.0 && !(i >= 1 || s.cond.is_some_and(|c| matches!(c.cmp, Cmp::Lt | Cmp::Le) && c.val <= 0.0))); }
        }
        (n.saturating_sub(1), v < 0.0 && n <= 1)
    }

    pub fn number(&self, v: f64, date1904: bool, out: &mut String) -> Option<Rgb> {
        if !v.is_finite() { out.push_str("#NUM!"); return None; }
        if self.general { general(v, out); return None; }
        let (idx, minus) = self.pick(v);
        let sec = &self.sections[idx];
        match sec.kind {
            Kind::Date => if !write_date(sec, v, date1904, out) { out.push_str("########"); },
            Kind::Text => general(v, out),
            Kind::Number => { if minus { out.push('-'); } write_number(sec, v.abs(), out); }
        }
        sec.color
    }

    pub fn text(&self, s: &str, out: &mut String) -> Option<Rgb> {
        let Some(sec) = self.text_section() else { out.push_str(s); return None; };
        for t in &sec.toks { match t { Tok::Text | Tok::General => out.push_str(s), Tok::Lit(l) => out.push_str(l), Tok::Percent => out.push('%'), Tok::Point => out.push('.'), Tok::Slash => out.push('/'), _ => {} } }
        sec.color
    }
}

pub fn parse(code: &str) -> Format {
    let general = code.trim().eq_ignore_ascii_case("general");
    let mut sections: Vec<Section> = split_sections(code).iter().map(|s| parse_section(s)).collect();
    if sections.is_empty() { sections.push(parse_section("General")); }
    Format { sections, general }
}

fn split_sections(code: &str) -> Vec<String> {
    let (mut out, mut cur, mut chars, mut in_q, mut in_b) = (Vec::new(), String::new(), code.chars(), false, false);
    while let Some(c) = chars.next() {
        match c {
            '"' if !in_b => { in_q = !in_q; cur.push(c); }
            '\\' | '_' | '*' if !in_q && !in_b => { cur.push(c); if let Some(n) = chars.next() { cur.push(n); } }
            '[' if !in_q => { in_b = true; cur.push(c); } ']' if !in_q => { in_b = false; cur.push(c); }
            ';' if !in_q && !in_b => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur); out
}

fn push_lit(toks: &mut Vec<Tok>, s: &str) {
    if !s.is_empty() { if let Some(Tok::Lit(l)) = toks.last_mut() { l.push_str(s); } else { toks.push(Tok::Lit(s.into())); } }
}
fn starts_ci(chars: &[char], i: usize, pat: &str) -> bool { pat.chars().enumerate().all(|(k, p)| chars.get(i + k).is_some_and(|c| c.to_ascii_lowercase() == p)) }
fn named_color(name: &str) -> Option<Rgb> {
    let n = name.trim().to_ascii_lowercase();
    Some(match n.as_str() {
        "black" => Rgb(0,0,0), "blue" => Rgb(0,0,255), "cyan" => Rgb(0,255,255), "green" => Rgb(0,255,0),
        "magenta" => Rgb(255,0,255), "red" => Rgb(255,0,0), "white" => Rgb(255,255,255), "yellow" => Rgb(255,255,0),
        _ => { let k: usize = n.strip_prefix("color")?.trim().parse().ok()?; return (1..=56).contains(&k).then(|| color::indexed(k + 7, &[])).flatten(); }
    })
}
fn parse_cond(s: &str) -> Option<Cond> {
    let (cmp, rest) = [("<=",Cmp::Le),(">=",Cmp::Ge),("<>",Cmp::Ne),("<",Cmp::Lt),(">",Cmp::Gt),("=",Cmp::Eq)].into_iter().find_map(|(p, c)| s.strip_prefix(p).map(|r| (c, r)))?;
    Some(Cond { cmp, val: rest.trim().parse().ok()? })
}

fn parse_section(src: &str) -> Section {
    let chars: Vec<char> = src.chars().collect();
    let (n, mut toks, mut cond, mut color, mut zh, mut i) = (chars.len(), Vec::new(), None, None, false, 0);
    while i < n {
        let c = chars[i];
        match c {
            '"' => { let mut j = i + 1; let mut s = String::new(); while j < n && chars[j] != '"' { s.push(chars[j]); j += 1; } push_lit(&mut toks, &s); i = j + 1; }
            '\\' => { if let Some(&ch) = chars.get(i + 1) { push_lit(&mut toks, &ch.to_string()); } i += 2; }
            '_' => { push_lit(&mut toks, " "); i += 2; } '*' => i += 2,
            '[' => {
                let mut j = i + 1; let mut s = String::new(); while j < n && chars[j] != ']' { s.push(chars[j]); j += 1; }
                i = j + 1; let t = s.trim();
                if let Some(rest) = t.strip_prefix('$') {
                    let (cur, lcid) = rest.rfind('-').map_or((rest, ""), |k| (&rest[..k], &rest[k + 1..]));
                    push_lit(&mut toks, cur); if u32::from_str_radix(lcid, 16).is_ok_and(|l| l & 0xFF == 0x04) { zh = true; }
                } else if let Some(c) = parse_cond(t) { cond = Some(c); }
                else if let Some(c) = named_color(t) { color = Some(c); }
                else { let b = t.to_ascii_lowercase(); let b = b.as_bytes(); if !b.is_empty() && b.len() <= 2 && b.iter().all(|x| *x == b[0]) && matches!(b[0], b'h'|b'm'|b's') { toks.push(Tok::Elapsed(b[0], b.len() as u8)); } }
            }
            '0' | '#' | '?' => { toks.push(Tok::Digit(c as u8)); i += 1; }
            '.' => {
                if matches!(toks.last(), Some(Tok::Sec(_) | Tok::Elapsed(b's', _))) && chars.get(i + 1) == Some(&'0') {
                    let mut j = i + 1; while j < n && chars[j] == '0' { j += 1; } toks.push(Tok::Frac((j - i - 1).min(3) as u8)); i = j;
                } else { toks.push(Tok::Point); i += 1; }
            }
            ',' => { toks.push(Tok::Comma); i += 1; } '%' => { toks.push(Tok::Percent); i += 1; } '/' => { toks.push(Tok::Slash); i += 1; } '@' => { toks.push(Tok::Text); i += 1; }
            'E' | 'e' if matches!(chars.get(i + 1), Some('+' | '-')) => { toks.push(Tok::Exp(chars[i + 1] == '+')); i += 2; }
            'G' | 'g' if starts_ci(&chars, i, "general") => { toks.push(Tok::General); i += 7; }
            'y'|'Y'|'m'|'M'|'d'|'D'|'h'|'H'|'s'|'S' => {
                let lc = c.to_ascii_lowercase(); let mut j = i; while j < n && chars[j].to_ascii_lowercase() == lc { j += 1; }
                let len = (j - i) as u8;
                toks.push(match lc { 'y' => Tok::Year(if len <= 2 { 2 } else { 4 }), 'm' => Tok::Month(len.min(5)), 'd' => Tok::Day(len.min(4)), 'h' => Tok::Hour(len.min(2)), _ => Tok::Sec(len.min(2)) });
                i = j;
            }
            'a' | 'A' => {
                if starts_ci(&chars, i, "am/pm") { toks.push(Tok::Ampm(Ampm { short: false, lower: chars[i] == 'a' && chars[i + 1] == 'm', cn: false })); i += 5; }
                else if starts_ci(&chars, i, "a/p") { toks.push(Tok::Ampm(Ampm { short: true, lower: chars[i] == 'a', cn: false })); i += 3; }
                else {
                    let mut j = i; while j < n && chars[j].to_ascii_lowercase() == 'a' { j += 1; }
                    if j - i >= 3 { toks.push(Tok::CnWeek((j - i).min(4) as u8)); } else { push_lit(&mut toks, &chars[i..j].iter().collect::<String>()); }
                    i = j;
                }
            }
            '上' if chars[i..].starts_with(&['上','午','/','下','午']) => { toks.push(Tok::Ampm(Ampm { short: false, lower: false, cn: true })); i += 5; }
            _ => { push_lit(&mut toks, &c.to_string()); i += 1; }
        }
    }
    let mut sec = Section { cond, color, toks, kind: Kind::Number, num: NumInfo::default(), hour12: false, frac_digits: 0, zh };
    analyze(&mut sec); sec
}

fn analyze(sec: &mut Section) {
    if sec.toks.iter().any(|t| matches!(t, Tok::Year(_)|Tok::Month(_)|Tok::Min(_)|Tok::Day(_)|Tok::Hour(_)|Tok::Sec(_)|Tok::Ampm(_)|Tok::Elapsed(..)|Tok::CnWeek(_))) {
        sec.kind = Kind::Date;
        for i in 0..sec.toks.len() {
            let Tok::Month(w) = sec.toks[i] else { continue };
            if w <= 2 && (matches!(sec.toks[..i].iter().rev().find(|t| !matches!(t, Tok::Lit(_))), Some(Tok::Hour(_) | Tok::Elapsed(b'h', _)))
                || matches!(sec.toks[i + 1..].iter().find(|t| !matches!(t, Tok::Lit(_))), Some(Tok::Sec(_) | Tok::Elapsed(b's', _)))) { sec.toks[i] = Tok::Min(w); }
        }
        sec.hour12 = sec.toks.iter().any(|t| matches!(t, Tok::Ampm(_)));
        sec.frac_digits = sec.toks.iter().filter_map(|t| if let Tok::Frac(d) = t { Some(*d) } else { None }).max().unwrap_or(0);
        return;
    }
    if !sec.toks.iter().any(|t| matches!(t, Tok::Digit(_))) && sec.toks.iter().any(|t| matches!(t, Tok::Text)) { sec.kind = Kind::Text; return; }
    let (first, last) = (sec.toks.iter().position(|t| matches!(t, Tok::Digit(_))), sec.toks.iter().rposition(|t| matches!(t, Tok::Digit(_))));
    let (mut info, mut toks) = (NumInfo::default(), Vec::with_capacity(sec.toks.len()));
    for (i, t) in std::mem::take(&mut sec.toks).into_iter().enumerate() {
        match (&t, first, last) {
            (Tok::Comma, Some(f), Some(l)) if i > f && i < l => info.thousands = true,
            (Tok::Comma, Some(f), Some(l)) if i > l && i > f => info.scale += 1,
            (Tok::Comma, ..) => push_lit(&mut toks, ","), (Tok::Lit(s), ..) => push_lit(&mut toks, s), _ => toks.push(t),
        }
    }
    info.pct = toks.iter().filter(|t| matches!(t, Tok::Percent)).count() as i32;
    info.point = toks.iter().position(|t| matches!(t, Tok::Point));
    info.exp = toks.iter().position(|t| matches!(t, Tok::Exp(_)));
    let end_int = [info.point, info.exp].into_iter().flatten().min().unwrap_or(toks.len());
    if let (Some(s), None, None) = (toks.iter().position(|t| matches!(t, Tok::Slash)), info.point, info.exp) {
        let (num_ph, den_ph) = (toks[..s].iter().rev().take_while(|t| matches!(t, Tok::Digit(_))).count(), toks[s + 1..].iter().take_while(|t| matches!(t, Tok::Digit(_))).count());
        let mut fixed = None;
        if den_ph == 0 {
            if let Some(Tok::Lit(l)) = toks.get_mut(s + 1) {
                let dlen = l.bytes().take_while(u8::is_ascii_digit).count();
                if let Ok(d) = l[..dlen].parse::<u32>() { if d > 0 { fixed = Some(d); *l = l[dlen..].into(); } }
            }
        }
        if num_ph > 0 && (den_ph > 0 || fixed.is_some()) {
            let num_start = s - num_ph;
            info.n_int = toks[..num_start].iter().filter(|t| matches!(t, Tok::Digit(_))).count();
            info.int_has_hash = toks[..num_start].iter().any(|t| matches!(t, Tok::Digit(b'#')));
            info.frac = Some(FracInfo { slash: s, num_start, num_ph, den_ph, fixed_den: fixed });
            sec.num = info; sec.toks = toks; return;
        }
    }
    for (i, t) in toks.iter().enumerate() {
        let Tok::Digit(k) = *t else { continue };
        if info.exp.is_some_and(|e| i > e) { info.exp_digits += 1; }
        else if info.point.is_some_and(|p| i > p) { info.n_frac += 1; }
        else if i < end_int { info.n_int += 1; if k == b'#' { info.int_has_hash = true; } }
    }
    sec.num = info; sec.toks = toks;
}

struct StackBuf { buf: [u8; 48], len: usize }
impl Write for StackBuf {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        let b = s.as_bytes(); if self.len + b.len() > self.buf.len() { return Err(std::fmt::Error); }
        self.buf[self.len..self.len + b.len()].copy_from_slice(b); self.len += b.len(); Ok(())
    }
}
struct Sig { d: [u8; 15], e: i32 }
fn sig15(x: f64) -> Sig {
    let mut buf = StackBuf { buf: [0; 48], len: 0 }; let _ = write!(buf, "{:.14e}", x);
    let s = unsafe { std::str::from_utf8_unchecked(&buf.buf[..buf.len]) };
    let (m, ex) = s.split_once('e').unwrap_or((s, "0"));
    let (mut d, mut k) = ([0u8; 15], 0);
    for b in m.bytes() { if b.is_ascii_digit() && k < 15 { d[k] = b - b'0'; k += 1; } }
    Sig { d, e: ex.parse().unwrap_or(0) }
}
#[inline] fn digit_at(sig: &Sig, s: i32) -> u8 { if (0..15).contains(&s) { sig.d[s as usize] } else { 0 } }
#[inline] fn add_carry(digits: &mut [u8]) -> bool {
    for d in digits.iter_mut().rev() { if *d == b'9' { *d = b'0'; } else { *d += 1; return false; } }
    true
}

enum Rounded { Stack { buf: [u8; 48], start: usize, int_end: usize, total: usize }, Heap { buf: Vec<u8>, int_end: usize } }
impl Rounded {
    fn parts(&self) -> (&str, &str) {
        let (ib, fb) = match self { Self::Stack { buf, start, int_end, total } => (&buf[*start..*int_end], &buf[*int_end..*total]), Self::Heap { buf, int_end } => (&buf[..*int_end], &buf[*int_end..]) };
        unsafe { (std::str::from_utf8_unchecked(ib), std::str::from_utf8_unchecked(fb)) }
    }
}
fn dec_round(sig: &Sig, e: i32, n_frac: usize) -> Rounded {
    let (ni, n_int) = (e + 1, (e + 1).max(0) as usize);
    let total = n_int + n_frac;
    let round_up = digit_at(sig, ni + n_frac as i32) >= 5;
    if total <= 46 {
        let (mut buf, mut start) = ([0u8; 48], 1);
        for i in 0..n_int { buf[start + i] = b'0' + digit_at(sig, i as i32); }
        let int_end = start + n_int;
        for j in 0..n_frac { buf[int_end + j] = b'0' + digit_at(sig, ni + j as i32); }
        if round_up && add_carry(&mut buf[start..int_end + n_frac]) { start = 0; buf[0] = b'1'; }
        if int_end == start { buf[0] = b'0'; return Rounded::Stack { buf, start: 0, int_end: 1, total: 1 + n_frac }; }
        return Rounded::Stack { buf, start, int_end, total: int_end + n_frac };
    }
    let mut buf = Vec::with_capacity(total + 1);
    for i in 0..n_int { buf.push(b'0' + digit_at(sig, i as i32)); }
    let mut int_end = n_int;
    for j in 0..n_frac { buf.push(b'0' + digit_at(sig, ni + j as i32)); }
    if round_up && add_carry(&mut buf) { buf.insert(0, b'1'); int_end += 1; }
    if int_end == 0 { buf.insert(0, b'0'); int_end = 1; }
    Rounded::Heap { buf, int_end }
}

pub fn general(v: f64, out: &mut String) {
    if v == 0.0 { out.push('0'); return; }
    if !v.is_finite() { out.push_str("#NUM!"); return; }
    let (neg, a) = (v < 0.0, v.abs());
    if a.fract() == 0.0 && a < 1e11 { if neg { out.push('-'); } push_u64(out, a as u64); return; }
    let (sig, sign) = (sig15(a), neg as i32);
    if (-4..11).contains(&sig.e) {
        let r = dec_round(&sig, sig.e, (10 - sign - (sig.e + 1).max(1)).max(0) as usize);
        let (ip, fp) = r.parts();
        if ip.len() <= 11 {
            if neg { out.push('-'); } out.push_str(ip);
            let fp = fp.trim_end_matches('0'); if !fp.is_empty() { out.push('.'); out.push_str(fp); }
            return;
        }
    }
    let mut e = sig.e;
    let r = dec_round(&sig, 0, (11 - sign - if e.abs() >= 100 { 5 } else { 4 } - 2).max(0) as usize);
    let (mut ip, mut fp) = r.parts();
    if ip.len() > 1 { e += 1; ip = "1"; fp = ""; }
    if neg { out.push('-'); } out.push_str(ip);
    let fp = fp.trim_end_matches('0'); if !fp.is_empty() { out.push('.'); out.push_str(fp); }
    out.push('E'); out.push(if e < 0 { '-' } else { '+' });
    let ea = e.unsigned_abs(); if ea < 10 { out.push('0'); } push_u32(out, ea);
}

fn write_number(sec: &Section, x: f64, out: &mut String) {
    let (info, mut v) = (&sec.num, x);
    if info.pct > 0 { v *= 10f64.powi(2 * info.pct); }
    if info.scale > 0 { v /= 1000f64.powi(info.scale); }
    if let Some(f) = &info.frac { write_fraction(sec, f, v, out); return; }
    let (r, exp) = if info.exp.is_some() { let (r, e) = sci_parts(v, info); (r, Some(e)) } else { let sig = sig15(v); (dec_round(&sig, sig.e, info.n_frac), None) };
    let (ip, fp) = r.parts();
    let (ds, last_sig) = (if ip == "0" { "" } else { ip }, fp.bytes().rposition(|b| b != b'0'));
    let (mut int_seen, mut frac_seen, mut head_done) = (0usize, 0usize, false);
    let emit_head = |out: &mut String, from: usize| {
        let (len, mut q) = (ds.len(), ds.len());
        while q > from { q -= 1; out.push(ds.as_bytes()[len - 1 - q] as char); if info.thousands && q > 0 && q % 3 == 0 { out.push(','); } }
    };
    for (i, t) in sec.toks.iter().enumerate() {
        match t {
            Tok::Digit(k) => {
                if info.exp.is_some_and(|e| i > e) { continue; }
                if info.point.is_some_and(|p| i > p) {
                    let j = frac_seen; frac_seen += 1;
                    if last_sig.is_some_and(|l| j <= l) { out.push(fp.as_bytes().get(j).copied().unwrap_or(b'0') as char); }
                    else if *k == b'0' { out.push('0'); } else if *k == b'?' { out.push(' '); }
                } else {
                    if !head_done { head_done = true; emit_head(out, info.n_int); }
                    let p = info.n_int - 1 - int_seen; int_seen += 1;
                    let digit = if p < ds.len() { out.push(ds.as_bytes()[ds.len() - 1 - p] as char); true }
                        else if *k == b'0' { out.push('0'); true } else { if *k == b'?' { out.push(' '); } false };
                    if digit && info.thousands && p > 0 && p % 3 == 0 { out.push(','); }
                }
            }
            Tok::Point => { if info.n_int == 0 && !head_done && info.exp.is_none() { head_done = true; emit_head(out, 0); } out.push('.'); }
            Tok::Exp(plus) => {
                if info.n_int == 0 && !head_done { head_done = true; emit_head(out, 0); }
                let e = exp.unwrap_or(0); out.push('E'); if e < 0 { out.push('-'); } else if *plus { out.push('+'); }
                let _ = write!(out, "{:0w$}", e.abs(), w = info.exp_digits.max(1));
            }
            Tok::Percent => out.push('%'), Tok::Slash => out.push('/'), Tok::Lit(l) => out.push_str(l), Tok::General => general(x, out), _ => {}
        }
    }
}

fn sci_parts(v: f64, info: &NumInfo) -> (Rounded, i32) {
    let sig = sig15(v);
    if sig.d[0] == 0 { return (dec_round(&sig, 0, info.n_frac), 0); }
    let (n_int, eng) = (info.n_int.max(1) as i32, info.n_int > 1 && info.int_has_hash);
    let (step, mut exp) = (if eng { n_int } else { 1 }, if eng { sig.e.div_euclid(n_int) * n_int } else { sig.e - (n_int - 1) });
    loop {
        let r = dec_round(&sig, sig.e - exp, info.n_frac);
        if r.parts().0.len() as i32 > n_int && r.parts().0 != "0" { exp += step; continue; }
        return (r, exp);
    }
}

fn write_fraction(sec: &Section, f: &FracInfo, v: f64, out: &mut String) {
    let (info, has_int, whole_f) = (&sec.num, sec.num.n_int > 0, v.trunc());
    let frac = if has_int { v - whole_f } else { v };
    let range = f.fixed_den.map_or_else(|| 1..=(10u32.pow(f.den_ph.min(4) as u32) - 1).max(1), |d| d..=d);
    let (mut p, mut q, mut best) = (0u64, 1u64, f64::MAX);
    for den in range {
        let num = (frac * den as f64).round(); let err = (frac - num / den as f64).abs();
        if err < best - 1e-12 { best = err; p = num as u64; q = den as u64; if err == 0.0 { break; } }
    }
    let mut whole = whole_f as u64;
    if has_int && p == q { whole += 1; p = 0; }
    let (ds_s, num_s, den_s, mut int_seen, mut i) = (whole.to_string(), p.to_string(), q.to_string(), 0usize, 0usize);
    let ds = if whole == 0 { "" } else { ds_s.as_str() };
    while i < sec.toks.len() {
        if i == f.num_start {
            if p != 0 || !has_int {
                for _ in num_s.len()..f.num_ph { out.push(' '); }
                out.push_str(&num_s); out.push('/'); out.push_str(&den_s);
                if f.fixed_den.is_none() { for _ in den_s.len()..f.den_ph { out.push(' '); } }
            } else if sec.toks[f.num_start..f.slash].iter().any(|t| matches!(t, Tok::Digit(b'?'))) {
                for _ in 0..f.num_ph + 1 + if f.fixed_den.is_some() { den_s.len() } else { f.den_ph } { out.push(' '); }
            }
            i = f.slash + 1 + f.den_ph; continue;
        }
        match &sec.toks[i] {
            Tok::Digit(k) if i < f.num_start => {
                let pos = info.n_int - 1 - int_seen; int_seen += 1;
                if int_seen == 1 { let mut q2 = ds.len(); while q2 > info.n_int { q2 -= 1; out.push(ds.as_bytes()[ds.len() - 1 - q2] as char); } }
                if pos < ds.len() { out.push(ds.as_bytes()[ds.len() - 1 - pos] as char); } else if *k == b'0' { out.push('0'); } else if *k == b'?' { out.push(' '); }
            }
            Tok::Lit(l) => out.push_str(l), Tok::Percent => out.push('%'), _ => {}
        }
        i += 1;
    }
}

const EN_MONTHS: [&str; 12] = ["January","February","March","April","May","June","July","August","September","October","November","December"];
const EN_DAYS: [&str; 7] = ["Sunday","Monday","Tuesday","Wednesday","Thursday","Friday","Saturday"];
const CN_NUM: [&str; 12] = ["一","二","三","四","五","六","七","八","九","十","十一","十二"];
const CN_WEEK: [&str; 7] = ["日","一","二","三","四","五","六"];

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y }; let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
    era * 146097 + (yoe * 365 + yoe / 4 - yoe / 100 + (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1) - 719468
}
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468; let (era, doe) = (z.div_euclid(146097), z.rem_euclid(146097));
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); let mp = (5 * doy + 2) / 153;
    let (d, m) = ((doy - (153 * mp + 2) / 5 + 1) as u32, if mp < 10 { mp + 3 } else { mp - 9 } as u32);
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}
pub fn serial_from_ymd(y: i64, m: i64, d: i64, date1904: bool) -> f64 {
    let unix = days_from_civil(y, m, d);
    if date1904 { return (unix - days_from_civil(1904, 1, 1)) as f64; }
    let s = unix + 25569; (if s < 61 { s - 1 } else { s }) as f64
}
#[inline] fn push2(out: &mut String, n: u32) { if n < 10 { out.push('0'); } push_u32(out, n); }

fn write_date(sec: &Section, serial: f64, date1904: bool, out: &mut String) -> bool {
    if serial < 0.0 || serial >= 2_958_466.0 { return false; }
    let gran: i64 = match sec.frac_digits { 0 => 1000, 1 => 100, 2 => 10, _ => 1 };
    let total_ms = ((serial * 86_400_000.0).round() as i64 + gran / 2) / gran * gran;
    let (days, tms) = (total_ms.div_euclid(86_400_000), total_ms.rem_euclid(86_400_000));
    let (y, m, d, wd) = if date1904 {
        let u = days + days_from_civil(1904, 1, 1); let (y, m, d) = civil_from_days(u); (y, m, d, (u + 4).rem_euclid(7) as usize)
    } else {
        let (y, m, d) = match days { 0 => (1900, 1, 0), 60 => (1900, 2, 29), _ => civil_from_days(days - if days < 60 { 25568 } else { 25569 }) };
        (y, m, d, (days - 1).rem_euclid(7) as usize)
    };
    let (hour, minute, second, ms) = ((tms / 3_600_000) as u32, ((tms / 60_000) % 60) as u32, ((tms / 1000) % 60) as u32, (tms % 1000) as u32);
    let mi = m.clamp(1, 12) as usize - 1;
    for t in &sec.toks {
        match t {
            Tok::Lit(l) => out.push_str(l),
            Tok::Year(2) => push2(out, y.rem_euclid(100) as u32), Tok::Year(_) => { let _ = write!(out, "{y:04}"); }
            Tok::Month(1) => push_u32(out, m), Tok::Month(2) => push2(out, m),
            Tok::Month(3) if sec.zh => { push_u32(out, m); out.push('月'); } Tok::Month(3) => out.push_str(&EN_MONTHS[mi][..3]),
            Tok::Month(4) if sec.zh => { out.push_str(CN_NUM[mi]); out.push('月'); } Tok::Month(4) => out.push_str(EN_MONTHS[mi]),
            Tok::Month(_) => out.push_str(&EN_MONTHS[mi][..1]),
            Tok::Day(1) => push_u32(out, d), Tok::Day(2) => push2(out, d),
            Tok::Day(3) if sec.zh => { out.push('周'); out.push_str(CN_WEEK[wd]); } Tok::Day(3) => out.push_str(&EN_DAYS[wd][..3]),
            Tok::Day(_) if sec.zh => { out.push_str("星期"); out.push_str(CN_WEEK[wd]); } Tok::Day(_) => out.push_str(EN_DAYS[wd]),
            Tok::CnWeek(3) => out.push_str(CN_WEEK[wd]), Tok::CnWeek(_) => { out.push_str("星期"); out.push_str(CN_WEEK[wd]); }
            Tok::Hour(w) => { let h = if sec.hour12 { if hour % 12 == 0 { 12 } else { hour % 12 } } else { hour }; if *w >= 2 { push2(out, h); } else { push_u32(out, h); } }
            Tok::Min(w) => if *w >= 2 { push2(out, minute); } else { push_u32(out, minute); },
            Tok::Sec(w) => if *w >= 2 { push2(out, second); } else { push_u32(out, second); },
            Tok::Frac(fd) => { out.push('.'); let b = [b'0' + (ms / 100) as u8, b'0' + ((ms / 10) % 10) as u8, b'0' + (ms % 10) as u8]; out.push_str(unsafe { std::str::from_utf8_unchecked(&b[..(*fd as usize).min(3)]) }); }
            Tok::Ampm(a) => {
                let s = if a.cn { if hour >= 12 { "下午" } else { "上午" } } else if a.short { if hour >= 12 { "P" } else { "A" } } else if hour >= 12 { "PM" } else { "AM" };
                if a.lower { out.push_str(&s.to_ascii_lowercase()); } else { out.push_str(s); }
            }
            Tok::Elapsed(l, w) => { let v = match l { b'h' => total_ms / 3_600_000, b'm' => total_ms / 60_000, _ => total_ms / 1000 }; let _ = write!(out, "{v:0w$}", w = *w as usize); }
            Tok::Percent => out.push('%'), Tok::Point => out.push('.'), Tok::Slash => out.push('/'), Tok::Comma => out.push(','), _ => {}
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    fn n(code: &str, v: f64) -> String { let mut s = String::new(); parse(code).number(v, false, &mut s); s }
    fn t(code: &str, v: &str) -> String { let mut s = String::new(); parse(code).text(v, &mut s); s }
    fn ser(y: i64, m: i64, d: i64) -> f64 { serial_from_ymd(y, m, d, false) }
    #[test] fn general_numbers() {
        for (v, e) in [(0.0,"0"),(42.0,"42"),(-42.0,"-42"),(3.14159,"3.14159"),(0.1+0.2,"0.3"),(123456.789012345,"123456.789"),(1234567.891012,"1234567.891"),(0.123456789012,"0.123456789"),(-0.123456789012,"-0.12345679"),(12345678901.0,"12345678901"),(123456789012.0,"1.23457E+11"),(-123456789012.0,"-1.2346E+11"),(1e20,"1E+20"),(0.0001,"0.0001"),(0.00001,"1E-05"),(0.000012345,"1.2345E-05"),(1e-10,"1E-10"),(1.5e300,"1.5E+300"),(99999999999.5,"1E+11")] { assert_eq!(n("General", v), e); }
    }
    #[test] fn plain_digits() {
        for (f, v, e) in [("0",3.5,"4"),("0",2.5,"3"),("0",0.4,"0"),("0.00",3.14159,"3.14"),("0.00",2.675,"2.68"),("0.00",1.005,"1.01"),("0.00",0.5,"0.50"),("0.00",-0.5,"-0.50"),("0.0",9.96,"10.0"),("00000",42.0,"00042"),("000",12345.0,"12345"),("#",0.0,""),("#.##",0.5,".5"),("#.##",5.0,"5."),("0.##",1.5,"1.5"),("0.0?",1.5,"1.5 "),("???",5.0,"  5"),(".00",1.5,"1.50")] { assert_eq!(n(f, v), e); }
    }
    #[test] fn thousands_and_scale() {
        for (f, v, e) in [("#,##0",1234567.0,"1,234,567"),("#,##0",999.0,"999"),("#,##0",0.0,"0"),("#,##0.00",1234.5,"1,234.50"),("#,##0.00",-1234.567,"-1,234.57"),("0,000",5.0,"0,005"),("#,##0,",1234567.0,"1,235"),("0.0,,\"M\"",12_345_678.0,"12.3M"),("0,",1500.0,"2"),("#,###",1000.0,"1,000"),("#,###",12.0,"12")] { assert_eq!(n(f, v), e); }
    }
    #[test] fn percent_and_exp() {
        for (f, v, e) in [("0%",0.256,"26%"),("0.00%",0.12345,"12.35%"),("0.0%",0.07,"7.0%"),("0.00E+00",12345.0,"1.23E+04"),("0.00E+00",0.000123,"1.23E-04"),("0.0E+0",5.0,"5.0E+0"),("0.00E-00",12345.0,"1.23E04"),("##0.0E+0",12345.0,"12.3E+3"),("0.00E+00",0.0,"0.00E+00"),("0.0E+00",9.99e5,"1.0E+06"),("0.00E+00",-12345.0,"-1.23E+04")] { assert_eq!(n(f, v), e); }
    }
    #[test] fn literals_and_text() {
        for (f, v, e) in [("\"¥\"#,##0.00",1234.5,"¥1,234.50"),("\"¥\"#,##0.00",-1234.5,"-¥1,234.50"),("0\"元\"",5.0,"5元"),("\\$0.00",3.0,"$3.00"),("[$¥-804]#,##0.00",99.5,"¥99.50"),("[$$-409]#,##0",1200.0,"$1,200"),("[$-409]0.0",1.25,"1.3"),("000-0000-0000",13812345678.0,"138-1234-5678"),("(###) ###-####",5551234567.0,"(555) 123-4567"),("0_);(0)",5.0,"5 "),("0_);(0)",-5.0,"(5)"),("\"abc\"",5.0,"abc"),("0 \"kg\"",5.0,"5 kg"),("@",12.5,"12.5")] { assert_eq!(n(f, v), e); }
        for (f, v, e) in [("@","hi","hi"),("\"前缀\"@","x","前缀x"),("0;0;0;\"[\"@\"]\"","x","[x]"),("0.00","abc","abc")] { assert_eq!(t(f, v), e); }
    }
    #[test] fn sections_and_conditions() {
        for (f, v, e) in [("0;(0)",5.0,"5"),("0;(0)",-5.0,"(5)"),("0;(0)",0.0,"0"),("0;-0;\"零\"",0.0,"零"),("0;-0;\"零\"",7.0,"7"),("0;-0;\"零\"",-7.0,"-7"),("[>100]\"big\";\"small\"",150.0,"big"),("[>100]\"big\";\"small\"",50.0,"small"),("[<1000]0;[<1000000]0.0,\"K\";0.0,,\"M\"",500.0,"500"),("[<1000]0;[<1000000]0.0,\"K\";0.0,,\"M\"",25_000.0,"25.0K"),("[<1000]0;[<1000000]0.0,\"K\";0.0,,\"M\"",2_500_000.0,"2.5M"),("[=1]\"one\";[=2]\"two\";\"many\"",2.0,"two"),("#,##0;[Red]-#,##0",-1234.0,"-1,234"),(";;;",5.0,""),("0;;",-5.0,"")] { assert_eq!(n(f, v), e); }
    }
    #[test] fn colors() {
        let mut s = String::new(); assert_eq!(parse("[Red]0.0;[Blue]-0.0").number(-2.0, false, &mut s), Some(Rgb(0, 0, 255))); assert_eq!(s, "-2.0");
        for (f, c) in [("[Red]0",Some(Rgb(255,0,0))),("[Green]0",Some(Rgb(0,255,0))),("0",None),("[Color 3]0",Some(Rgb(255,0,0)))] { s.clear(); assert_eq!(parse(f).number(1.0, false, &mut s), c); }
    }
    #[test] fn builtins() {
        let (f, d) = (|id: u32, v: f64| n(builtin(id).unwrap(), v), ser(2024, 3, 5));
        for (id, v, e) in [(1,12.6,"13"),(2,12.6,"12.60"),(3,1234567.0,"1,234,567"),(4,1234.5,"1,234.50"),(9,0.5,"50%"),(10,0.1234,"12.34%"),(11,12345.0,"1.23E+04"),(37,-1234.0,"(1,234)"),(37,1234.0,"1,234 "),(5,12.0,"¥12 "),(8,-12.5,"(¥12.50)"),(41,1234.0," 1,234 "),(41,0.0," - "),(48,12345.0,"12.3E+3"),(49,5.0,"5"),(14,d,"2024/3/5"),(22,d+0.5625,"2024/3/5 13:30"),(15,d,"5-Mar-24"),(16,d,"5-Mar"),(17,d,"Mar-24"),(18,0.5625,"1:30 PM"),(19,0.0,"12:00:00 AM"),(20,0.5625,"13:30"),(21,0.5625,"13:30:00"),(27,d,"2024年3月"),(31,d,"2024年3月5日"),(28,d,"3月5日"),(32,0.5625,"13时30分"),(33,0.5625,"13时30分00秒"),(34,0.5625,"下午1时30分"),(35,0.25,"上午6时00分00秒"),(45,0.0105,"15:07"),(46,1.5,"36:00:00"),(47,0.0001,"00:08.6")] { assert_eq!(f(id, v), e); }
        assert!(builtin(23).is_none());
    }
    #[test] fn dates() {
        for (f, v, e) in [("yyyy-mm-dd",45000.0,"2023-03-15"),("yyyy/m/d",1.0,"1900/1/1"),("yyyy/m/d",59.0,"1900/2/28"),("yyyy/m/d",60.0,"1900/2/29"),("yyyy/m/d",61.0,"1900/3/1"),("yyyy/m/d",0.0,"1900/1/0"),("yyyy-mm-dd",36526.0,"2000-01-01"),("yy.m.d",45000.0,"23.3.15"),("mmmm d, yyyy",45000.0,"March 15, 2023"),("mmm",45000.0,"Mar"),("mmmmm",45000.0,"M"),("dddd",45000.0,"Wednesday"),("ddd",45000.0,"Wed"),("dddd",1.0,"Sunday"),("dddd",61.0,"Thursday"),("aaaa",45000.0,"星期三"),("aaa",45000.0,"三"),("[$-804]dddd",45000.0,"星期三"),("[$-804]mmmm",45000.0,"三月"),("yyyy\"年\"m\"月\"d\"日\"",45000.0,"2023年3月15日"),("[$-F800]dddd, mmmm dd, yyyy",45000.0,"Wednesday, March 15, 2023"),("yyyy/m/d",-1.0,"########"),("yyyy/m/d",3_000_000.0,"########")] { assert_eq!(n(f, v), e); }
    }
    #[test] fn times() {
        for (f, v, e) in [("h:mm",0.5,"12:00"),("hh:mm:ss",0.75,"18:00:00"),("h:mm AM/PM",0.75,"6:00 PM"),("h:mm am/pm",0.25,"6:00 am"),("h:mm A/P",0.75,"6:00 P"),("h:mm:ss AM/PM",0.0,"12:00:00 AM"),("hh:mm",0.999999,"00:00"),("yyyy-mm-dd hh:mm:ss",45000.75,"2023-03-15 18:00:00"),("yyyy/m/d h:mm",45000.0+59.0/1440.0,"2023/3/15 0:59"),("mm:ss",0.0105,"15:07"),("mm:ss.0",0.0001,"00:08.6"),("h:mm:ss.00",0.5+0.123/86400.0,"12:00:00.12"),("[h]:mm:ss",1.5,"36:00:00"),("[h]:mm",2.0/24.0+5.0/1440.0,"2:05"),("[mm]:ss",0.01,"14:24"),("[ss]",0.001,"86"),("上午/下午h:mm",0.75,"下午6:00"),("m",45000.0,"3"),("h m",0.5+7.0/1440.0,"12 7"),("m/d/yy",45000.0,"3/15/23")] { assert_eq!(n(f, v), e); }
    }
    #[test] fn date1904() {
        let mut s = String::new(); parse("yyyy-mm-dd").number(0.0, true, &mut s); assert_eq!(s, "1904-01-01");
        s.clear(); parse("yyyy-mm-dd").number(1462.0, true, &mut s); assert_eq!(s, "1908-01-02");
        assert_eq!((serial_from_ymd(1904, 1, 1, true), serial_from_ymd(2023, 3, 15, false)), (0.0, 45000.0));
        s.clear(); parse("dddd").number(0.0, true, &mut s); assert_eq!(s, "Friday");
    }
    #[test] fn fractions() {
        for (f, v, e) in [("# ?/?",1.5,"1 1/2"),("# ?/?",0.5," 1/2"),("# ?/?",3.0,"3    "),("# ??/??",0.3333333,"  1/3 "),("?/?",0.75,"3/4"),("?/?",1.75,"7/4"),("# ?/8",1.25,"1 2/8"),("# ??/??",1.25,"1  1/4 "),("# ?/?",2.9999,"3    "),("?/?",0.0,"0/1")] { assert_eq!(n(f, v), e); }
    }
    #[test] fn wps_style_formats() {
        let acct = "_ * #,##0_ ;_ * \\-#,##0_ ;_ * \"-\"_ ;_ @_ ";
        assert_eq!((n(acct,1234.0),n(acct,-1234.0),n(acct,0.0),t(acct,"abc")), (" 1,234 ".into()," -1,234 ".into()," - ".into()," abc ".into()));
        let cny = "_ \"￥\"* #,##0.00_ ;_ \"￥\"* \\-#,##0.00_ ;_ \"￥\"* \"-\"??_ ;_ @_ ";
        assert_eq!((n(cny,12.5),n(cny,-3.0),n(cny,0.0)), (" ￥12.50 ".into()," ￥-3.00 ".into()," ￥-   ".into()));
        assert_eq!((n("yyyy-MM-dd HH:mm:ss",45000.75),n("HH:MM:SS",0.75),n("0.0_);[Red](0.0)",-1.25),n("#,##0.00_);[Red](#,##0.00)",1234.567)), ("2023-03-15 18:00:00".into(),"18:00:00".into(),"(1.3)".into(),"1,234.57 ".into()));
    }
    #[test] fn misc() {
        assert_eq!(n("General\" units\"", 5.0), "5 units");
        assert!(parse("yyyy/m/d").is_date() && !parse("0.00").is_date() && parse("General").is_general() && parse("@").has_text_section() && !parse("0.00").has_text_section());
        let mut s = String::new(); general(f64::NAN, &mut s); assert_eq!(s, "#NUM!");
    }
}
