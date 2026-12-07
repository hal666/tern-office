//! Plugin style sheet (`office.css`) and utility class helpers.

use crate::color::Rgb;
use std::fmt::Write;

const C8: [u8; 8] = [0, 36, 73, 109, 146, 182, 219, 255];
const C4: [u8; 4] = [0, 85, 170, 255];

#[inline] fn q8(v: u8) -> u8 { b'0' + ((v as u32 * 7 + 127) / 255) as u8 }
#[inline] fn q4(v: u8) -> u8 { b'0' + ((v as u32 * 3 + 127) / 255) as u8 }

#[inline]
pub fn push_class(out: &mut String, c: &str) {
    if !c.is_empty() {
        if !out.is_empty() { out.push(' '); }
        out.push_str(c);
    }
}

#[inline]
pub fn push_u32(out: &mut String, mut n: u32) {
    let mut b = [0u8; 10];
    let mut i = 10;
    loop { i -= 1; b[i] = b'0' + (n % 10) as u8; n /= 10; if n == 0 { break; } }
    out.push_str(unsafe { std::str::from_utf8_unchecked(&b[i..]) });
}

#[inline]
pub fn push_u64(out: &mut String, mut n: u64) {
    let mut b = [0u8; 20];
    let mut i = 20;
    loop { i -= 1; b[i] = b'0' + (n % 10) as u8; n /= 10; if n == 0 { break; } }
    out.push_str(unsafe { std::str::from_utf8_unchecked(&b[i..]) });
}

#[inline]
fn color_cls(pfx: u8, c: Rgb) -> [u8; 4] { [pfx, q8(c.0), q8(c.1), q8(c.2)] }

pub fn fg(c: Rgb) -> String { String::from_utf8(color_cls(b'c', c).to_vec()).unwrap() }
pub fn bg(c: Rgb) -> String { String::from_utf8(color_cls(b'k', c).to_vec()).unwrap() }

#[inline] pub fn bg_to(out: &mut String, c: Rgb) { let b = color_cls(b'k', c); push_class(out, unsafe { std::str::from_utf8_unchecked(&b) }); }
#[inline] pub fn fg_to(out: &mut String, c: Rgb) { let b = color_cls(b'c', c); push_class(out, unsafe { std::str::from_utf8_unchecked(&b) }); }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side { Top, Right, Bottom, Left }
impl Side {
    #[inline] fn letter(self) -> char { match self { Self::Top => 't', Self::Right => 'r', Self::Bottom => 'b', Self::Left => 'l' } }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Line { Thin, Medium, Thick, Dashed, Dotted, Double }
impl Line {
    #[inline] fn code(self) -> char { match self { Self::Thin => '1', Self::Medium => '2', Self::Thick => '3', Self::Dashed => 'd', Self::Dotted => 'o', Self::Double => 'w' } }
    fn css(self) -> &'static str { match self { Self::Thin => "1px solid", Self::Medium => "2px solid", Self::Thick => "3px solid", Self::Dashed => "1px dashed", Self::Dotted => "1px dotted", Self::Double => "3px double" } }
    const ALL: [Line; 6] = [Self::Thin, Self::Medium, Self::Thick, Self::Dashed, Self::Dotted, Self::Double];
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Border { pub line: Line, pub color: Option<Rgb> }

#[inline]
pub fn border(out: &mut String, side: Side, b: Border) {
    let s = side.letter();
    out.push(' '); out.push('b'); out.push(s); out.push(b.line.code());
    if let Some(c) = b.color {
        if c != Rgb::BLACK {
            out.push_str(" bc"); out.push(s);
            let q = [q4(c.0), q4(c.1), q4(c.2)];
            out.push_str(unsafe { std::str::from_utf8_unchecked(&q) });
        }
    }
}

#[inline]
pub fn no_border(side: Side) -> &'static str {
    match side { Side::Top => "btn", Side::Right => "brn", Side::Bottom => "bbn", Side::Left => "bln" }
}

#[inline]
fn clamp_step(v: f64, step: f64, max: u32) -> Option<u32> {
    (v.is_finite() && v > 0.0).then(|| ((v / step).round() as u32).clamp(1, max))
}

#[inline] fn step_cls(pfx: &str, v: f64, step: f64, min: u32, max: u32) -> Option<String> { clamp_step(v, step, max).map(|n| format!("{pfx}{}", n.max(min))) }
#[inline] pub fn push_step(out: &mut String, pfx: &str, n: u32) { if !out.is_empty() { out.push(' '); } out.push_str(pfx); push_u32(out, n); }
#[inline] pub fn step_to(out: &mut String, pfx: &str, v: f64, step: f64, min: u32, max: u32) { if let Some(n) = clamp_step(v, step, max) { push_step(out, pfx, n.max(min)); } }

pub fn size(hp: f64) -> Option<String> { step_cls("f", hp, 1.0, 2, 200) }
pub fn size_to(out: &mut String, hp: f64) { step_to(out, "f", hp, 1.0, 2, 200); }
pub fn width(px: f64) -> Option<String> { step_cls("w", px, 4.0, 1, 600) }
pub fn width_to(out: &mut String, px: f64) { if let Some(n) = clamp_step(px, 4.0, 600) { push_step(out, "w", n); } }
pub fn max_width(px: f64) -> Option<String> { step_cls("mw", px, 4.0, 1, 600) }
pub fn pad_left(px: f64) -> Option<String> { step_cls("pl", px, 4.0, 1, 200) }
pub fn pad_right(px: f64) -> Option<String> { step_cls("pr", px, 4.0, 1, 200) }
pub fn pad_top(px: f64) -> Option<String> { step_cls("pt", px, 4.0, 1, 50) }
pub fn pad_bottom(px: f64) -> Option<String> { step_cls("pb", px, 4.0, 1, 50) }
pub fn pull_left(px: f64) -> Option<String> { step_cls("ml", px, 4.0, 1, 100) }
pub fn height(px: f64) -> Option<String> { step_cls("h", px, 2.0, 1, 300) }
pub fn indent_level(n: u32) -> Option<String> { (n > 0).then(|| format!("xi{}", n.min(15))) }
pub fn grid_cols(n: usize) -> String { format!("gt{}", n.clamp(1, 260)) }
pub fn col_span(n: usize) -> Option<String> { (n > 1).then(|| format!("gs{}", n.min(260))) }
pub fn row_span(n: usize) -> Option<String> { (n > 1).then(|| format!("gr{}", n.min(500))) }
pub const ZOOMS: [u32; 11] = [50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200];

const LATIN: [(&str, &str); 4] = [
    ("s", r#""Times New Roman",Tinos,Georgia"#), ("h", "Calibri,Carlito,Arial,Helvetica"),
    ("m", r#"Consolas,Menlo,"Courier New""#), ("imp", r#"Impact,"Arial Black""#),
];
const CJK: [(&str, &str, &str); 5] = [
    ("song", r#""Songti SC",STSong,SimSun,"Noto Serif CJK SC""#, "serif"),
    ("hei", r#""Heiti SC",STHeiti,SimHei,"PingFang SC""#, "sans-serif"),
    ("kai", r#""Kaiti SC",STKaiti,KaiTi"#, "serif"),
    ("fang", r#"STFangsong,FangSong,"Songti SC""#, "serif"),
    ("yh", r#""PingFang SC","Microsoft YaHei","Hiragino Sans GB""#, "sans-serif"),
];

fn family(name: &str) -> Option<(bool, usize)> {
    let t = name.trim();
    if t.is_empty() { return None; }
    let mut stack = [0u8; 64];
    let owned;
    let n: &str = if t.len() <= 64 {
        for (i, &b) in t.as_bytes().iter().enumerate() { stack[i] = b.to_ascii_lowercase(); }
        unsafe { std::str::from_utf8_unchecked(&stack[..t.len()]) }
    } else { owned = t.to_ascii_lowercase(); &owned };
    const RULES: [(&[&str], bool, usize); 10] = [
        (&["仿宋", "fangsong", "fang song"], true, 3),
        (&["雅黑", "yahei", "pingfang", "等线", "dengxian", "思源黑", "source han sans", "noto sans cjk", "hiragino sans"], true, 4),
        (&["宋", "song", "simsun", "nsimsun", "mincho", "明朝", "batang", "思源宋", "source han serif", "noto serif cjk"], true, 0),
        (&["黑", "hei", "simhei", "gothic", "ゴシック", "dotum", "gulim"], true, 1),
        (&["楷", "kai"], true, 2),
        (&["impact", "arial black"], false, 3),
        (&["courier", "consolas", "mono", "menlo", "monaco", "lucida console", "code"], false, 2),
        (&["sans", "arial", "helvetica", "calibri", "verdana", "tahoma", "segoe", "aptos", "trebuchet", "candara", "corbel", "gill"], false, 1),
        (&["times", "georgia", "cambria", "garamond", "book antiqua", "palatino", "serif", "minion", "constantia"], false, 0),
        (&["roman"], false, 0),
    ];
    RULES.iter().find(|(keys, _, _)| keys.iter().any(|k| n.contains(k))).map(|(_, cjk, i)| (*cjk, *i))
}

const FONT_LATIN: [&str; 4] = ["ffs", "ffh", "ffm", "ffimp"];
const FONT_CJK: [&str; 5] = ["ffsong", "ffhei", "ffkai", "fffang", "ffyh"];
const FONT_PAIR: [[&str; 5]; 4] = [
    ["ffs-song", "ffs-hei", "ffs-kai", "ffs-fang", "ffs-yh"],
    ["ffh-song", "ffh-hei", "ffh-kai", "ffh-fang", "ffh-yh"],
    ["ffm-song", "ffm-hei", "ffm-kai", "ffm-fang", "ffm-yh"],
    ["ffimp-song", "ffimp-hei", "ffimp-kai", "ffimp-fang", "ffimp-yh"],
];

pub fn font_class(name: &str) -> Option<&'static str> {
    family(name).map(|(cjk, i)| if cjk { FONT_CJK[i] } else { FONT_LATIN[i] })
}

pub fn font_pair(latin: &str, east_asia: &str) -> Option<&'static str> {
    match (family(latin), family(east_asia).filter(|(cjk, _)| *cjk)) {
        (Some((false, l)), Some((_, e))) => Some(FONT_PAIR[l][e]),
        (Some((cjk, i)), _) | (None, Some((cjk, i))) => Some(if cjk { FONT_CJK[i] } else { FONT_LATIN[i] }),
        _ => None,
    }
}

pub fn stylesheet() -> String {
    let mut s = String::with_capacity(200 * 1024);
    s.push_str(BASE); s.push('\n');
    let o = ".opv .";
    for (p, prop) in [("c", "color"), ("k", "background-color")] {
        for (r, &rv) in C8.iter().enumerate() { for (g, &gv) in C8.iter().enumerate() { for (b, &bv) in C8.iter().enumerate() {
            let _ = writeln!(s, "{o}{p}{r}{g}{b}{{{prop}:#{rv:02x}{gv:02x}{bv:02x}}}");
        }}}
    }
    let sides = [("t", "top"), ("r", "right"), ("b", "bottom"), ("l", "left")];
    for (l, name) in sides {
        for line in Line::ALL { let _ = writeln!(s, "{o}b{l}{}{{border-{name}:{} #000}}", line.code(), line.css()); }
        let _ = writeln!(s, "{o}b{l}n{{border-{name}:none}}");
    }
    for (l, name) in sides {
        for (r, &rv) in C4.iter().enumerate() { for (g, &gv) in C4.iter().enumerate() { for (b, &bv) in C4.iter().enumerate() {
            let _ = writeln!(s, "{o}bc{l}{r}{g}{b}{{border-{name}-color:#{rv:02x}{gv:02x}{bv:02x}}}");
        }}}
    }
    for n in 2..=200u32 { let _ = writeln!(s, "{o}f{n}{{font-size:{}px}}", fmt(n as f64 * 2.0 / 3.0)); }
    for n in 1..=600u32 { let px = n * 4; let _ = writeln!(s, "{o}w{n}{{width:{px}px;min-width:{px}px;max-width:{px}px}}"); }
    for n in 1..=600u32 { let _ = writeln!(s, "{o}mw{n}{{max-width:{}px}}", n * 4); }
    for n in 1..=100u32 { let _ = writeln!(s, "{o}mt{n}{{margin-top:{}px}}\n{o}mb{n}{{margin-bottom:{}px}}", n * 2, n * 2); }
    for n in 1..=200u32 { let _ = writeln!(s, "{o}pl{n}{{padding-left:{}px}}\n{o}pr{n}{{padding-right:{}px}}", n * 4, n * 4); }
    for n in 1..=50u32 { let _ = writeln!(s, "{o}pt{n}{{padding-top:{}px}}\n{o}pb{n}{{padding-bottom:{}px}}", n * 4, n * 4); }
    for n in 1..=100u32 { let _ = writeln!(s, "{o}ml{n}{{margin-left:-{}px}}", n * 4); }
    for n in 10..=80u32 { let _ = writeln!(s, "{o}lh{n}{{line-height:{}}}", fmt(n as f64 * 0.05)); }
    for n in 6..=160u32 { let _ = writeln!(s, "{o}lp{n}{{line-height:{n}px}}"); }
    for n in 1..=300u32 { let _ = writeln!(s, "{o}h{n}{{height:{}px}}", n * 2); }
    for n in 1..=15u32 { let _ = writeln!(s, "{o}xi{n}{{padding-left:{}px}}", n * 9 + 3); }
    for n in 1..=260u32 { let _ = writeln!(s, "{o}gt{n}{{grid-template-columns:repeat({n},max-content)}}"); }
    for n in 2..=260u32 { let _ = writeln!(s, "{o}gs{n}{{grid-column:span {n}}}"); }
    for n in 2..=500u32 { let _ = writeln!(s, "{o}gr{n}{{grid-row:span {n};height:auto}}"); }
    for (name, unit) in [("xa", 4), ("xb", 256), ("xd", 16384)] {
        for n in 1..64 { let _ = writeln!(s, "{o}{name}{n}{{--{name}:{}px}}", n * unit); }
    }
    for z in ZOOMS { if z != 100 { let _ = writeln!(s, ".opv.z{z}{{zoom:{}}}", fmt(z as f64 / 100.0)); } }
    s.push_str(UTIL);
    for (l, stack) in LATIN {
        let tail = match l { "s" => r#""Songti SC",SimSun,serif"#, "m" => r#""PingFang SC",monospace"#, _ => r#""PingFang SC","Microsoft YaHei",sans-serif"# };
        let _ = writeln!(s, "{o}ff{l}{{font-family:{stack},{tail}}}");
    }
    for (c, stack, generic) in CJK { let _ = writeln!(s, "{o}ff{c}{{font-family:{stack},{generic}}}"); }
    for (l, lstack) in LATIN { for (c, cstack, generic) in CJK { let _ = writeln!(s, "{o}ff{l}-{c}{{font-family:{lstack},{cstack},{generic}}}"); } }
    s
}

fn fmt(v: f64) -> String { format!("{v:.2}").trim_end_matches('0').trim_end_matches('.').to_string() }

const BASE: &str = r#"/* office-preview: generated by `office-preview css`; edit native/src/css.rs, not this file. */
.sf-main[data-surface='plugin.tern-office.doc']{padding:0;gap:0;overflow:hidden}
.opv{flex:1 1 0;min-height:0;overflow:auto;color:#000;background:light-dark(#e8e8ec,#232428);font-family:Calibri,Carlito,"PingFang SC","Microsoft YaHei",sans-serif;font-size:14.67px;line-height:1.2;white-space:normal}
.opv.opd{padding:16px 12px 24px}
.opv .pg{background:#fff;color:#000;margin:0 auto;padding:40px 48px;box-shadow:0 1px 4px rgb(0 0 0/28%);white-space:pre-wrap;overflow-wrap:break-word;tab-size:48px;line-height:1.15}
.opv .pg+.pg{margin-top:16px}
.opv p{margin:0;min-height:1em}
.opv h1,.opv h2,.opv h3,.opv h4{margin:0;font-size:inherit;font-weight:inherit}
.opv .sf-image{display:inline-block;vertical-align:bottom;max-width:100%}
.opv .sf-math{display:inline-block;vertical-align:middle}
.opv .sf-math.display{display:block}
.opv .in{display:inline-block}
.opv .lbl{display:inline-block;white-space:pre}
.opv .ph{display:inline-block;border:1px dashed #999;color:#666;padding:2px 8px;margin:2px 0;font-size:12px;background:#fafafa;white-space:normal}
.opv .tbx{border:1px solid #9a9a9a;padding:6px 8px;margin:4px 0}
.opv .hf{color:#444;font-size:.92em}
.opv .hfr{border-top:1px dashed #c8c8c8;margin:10px 0}
.opv .notes{border-top:1px solid #9a9a9a;margin-top:18px;padding-top:6px;font-size:.9em}
.opv .lnk{color:#0563c1;text-decoration-line:underline}
.opv .brk{display:block;height:0}
.opv .pbr{border-top:1px dashed #b0b0b0;margin:12px -48px;height:0}
.opv .xg{display:grid;width:max-content;background:#fff;color:#000;font-family:Calibri,Carlito,"PingFang SC","Microsoft YaHei",sans-serif;font-size:14.67px;line-height:1.25}
.xg>div{display:flex;flex-direction:column;justify-content:flex-end;box-sizing:border-box;min-width:0;height:20px;padding:1px 3px;white-space:pre;overflow:hidden;border-right:1px solid #e1e1e1;border-bottom:1px solid #e1e1e1}
.xg>div:has(>.xp){overflow:visible clip}
.xg .xp{display:block;flex:none;width:calc(100% + var(--xa,0px) + var(--xb,0px) + var(--xd,0px));overflow:hidden;pointer-events:none}
.xg>.xh,.xg>.xr,.xg>.xc{background:#f2f2f2;color:#5b5b5b;font-size:12px;font-weight:normal;justify-content:center;text-align:center;border-right-color:#cfcfcf;border-bottom-color:#cfcfcf;white-space:nowrap}
.xg>.xh{position:sticky;top:0;z-index:3}
.xg>.xr{position:sticky;left:0;z-index:2;min-width:36px}
.xg>.xc{position:sticky;top:0;left:0;z-index:4}
.xg>.vt{justify-content:flex-start}
.xg>.vm{justify-content:center}
.xg>.vb{justify-content:flex-end}
.xg>.fz{border-bottom:2px solid #a6a6a6}
.opxng>div{border-right-color:transparent;border-bottom-color:transparent}
.xg>.sel{box-shadow:inset 0 0 0 2px #217346;z-index:1}
.xg>.hl{box-shadow:inset 0 0 0 9999px rgb(255 166 0/16%)}
.xg>.sl{box-shadow:inset 0 0 0 9999px rgb(33 115 70/11%)}
.xg>.sel.hl{box-shadow:inset 0 0 0 2px #217346,inset 0 0 0 9999px rgb(255 166 0/16%)}
.xg>.sel.sl{box-shadow:inset 0 0 0 2px #217346,inset 0 0 0 9999px rgb(33 115 70/11%)}
.xg>.hh{background:#d3e9db;color:#1b6b3f;font-weight:600}
.opv .dg{display:grid;width:max-content}
.dg>div{display:flex;flex-direction:column;justify-content:flex-start;box-sizing:border-box;min-width:0;padding:0 7px}
.dg>.vm{justify-content:center}
.dg>.vb{justify-content:flex-end}
.opv .xs{color:light-dark(#555,#aaa);font-size:12px;margin:10px 0 4px}
.opv .xm{background:#fff;padding:8px;display:inline-block;margin:6px 8px 0 0;box-shadow:0 1px 3px rgb(0 0 0/20%)}
.opv .xmsg{color:light-dark(#555,#aaa);font-size:12.5px;margin:10px 2px}
.opv.opx{padding:8px 8px 24px}
.opv .tjc{margin-left:auto;margin-right:auto}
.opv .tjr{margin-left:auto}
"#;

const UTIL: &str = r#".opv .b{font-weight:bold}
.opv .nb{font-weight:normal}
.opv .i{font-style:italic}
.opv .u{text-decoration-line:underline}
.opv .uu{text-decoration-line:underline;text-decoration-style:double}
.opv .ud{text-decoration-line:underline;text-decoration-style:dotted}
.opv .uh{text-decoration-line:underline;text-decoration-style:dashed}
.opv .uw{text-decoration-line:underline;text-decoration-style:wavy}
.opv .s{text-decoration-line:line-through}
.opv .us{text-decoration-line:underline line-through}
.opv .sup{vertical-align:super;font-size:.66em}
.opv .sub{vertical-align:sub;font-size:.66em}
.opv .cap{text-transform:uppercase}
.opv .scap{text-transform:uppercase;font-size:.82em}
.opv .al{text-align:left}
.opv .ac{text-align:center}
.opv .ar{text-align:right}
.opv .aj{text-align:justify}
.opv .vt{vertical-align:top}
.opv .vm{vertical-align:middle}
.opv .vb{vertical-align:bottom}
.opv .ww{white-space:pre-wrap;overflow-wrap:break-word}
.opv .nw{white-space:pre}
.opv .ni{font-style:normal}
.opv .nu{text-decoration-line:none}
"#;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn office_css_is_current() {
        let on_disk = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../office.css")).unwrap_or_default();
        assert!(on_disk == stylesheet(), "office.css is stale: run `cargo run -q -- css > ../office.css` in native/");
    }
    #[test]
    fn sheet_fits_the_manifest_cap() { assert!(stylesheet().len() < 256 * 1024); }
    #[test]
    fn class_names() {
        assert_eq!((fg(Rgb(255, 0, 0)), bg(Rgb(0xD9, 0xE1, 0xF2))), ("c700".into(), "k667".into()));
        assert_eq!((size(22.0).as_deref(), width(64.0).as_deref()), (Some("f22"), Some("w16")));
        let mut s = String::new();
        border(&mut s, Side::Left, Border { line: Line::Thin, color: Some(Rgb(0x80, 0x80, 0x80)) });
        assert_eq!(s, " bl1 bcl222");
        for (name, exp) in [("宋体", "ffsong"), ("仿宋_GB2312", "fffang"), ("Microsoft Sans Serif", "ffh"), ("Arial Black", "ffimp"), ("Times New Roman", "ffs"), ("Noto Sans CJK SC", "ffyh")] {
            assert_eq!(font_class(name), Some(exp));
        }
        for (l, e, exp) in [("Times New Roman", "宋体", "ffs-song"), ("Calibri", "", "ffh"), ("", "微软雅黑", "ffyh"), ("黑体", "宋体", "ffhei"), ("Calibri", "Arial", "ffh")] {
            assert_eq!(font_pair(l, e), Some(exp));
        }
        assert!(stylesheet().contains(".opv .ffs-song{font-family:\"Times New Roman\""));
    }
}
