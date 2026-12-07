//! Colors: hex/ARGB parsing, document theme, Excel indexed palette, tints and blending.

use crate::xml::{attr, child, elems, is, prefix};
use roxmltree::Node;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)] pub struct Rgb(pub u8, pub u8, pub u8);
impl Rgb {
    pub const BLACK: Rgb = Rgb(0, 0, 0);
    pub const WHITE: Rgb = Rgb(255, 255, 255);
    pub fn from_u32(v: u32) -> Rgb { Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8) }
    pub fn hex(s: &str) -> Option<Rgb> {
        let s = s.trim().trim_start_matches('#'); let s = if s.len() == 8 { &s[2..] } else { s };
        (s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit())).then(|| u32::from_str_radix(s, 16).ok().map(Rgb::from_u32)).flatten()
    }
    fn to_hsl(self) -> (f64, f64, f64) {
        let (r, g, b) = (self.0 as f64 / 255.0, self.1 as f64 / 255.0, self.2 as f64 / 255.0);
        let (max, min) = (r.max(g).max(b), r.min(g).min(b)); let l = (max + min) / 2.0;
        if (max - min).abs() < 1e-9 { return (0.0, 0.0, l); }
        let d = max - min; let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
        let h = if max == r { (g - b) / d + if g < b { 6.0 } else { 0.0 } } else if max == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
        (h / 6.0, s, l)
    }
    fn from_hsl(h: f64, s: f64, l: f64) -> Rgb {
        let l = l.clamp(0.0, 1.0); if s <= 0.0 { let v = (l * 255.0).round() as u8; return Rgb(v, v, v); }
        let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s }; let p = 2.0 * l - q;
        let f = |mut t: f64| {
            if t < 0.0 { t += 1.0; } else if t > 1.0 { t -= 1.0; }
            let v = if t < 1.0 / 6.0 { p + (q - p) * 6.0 * t } else if t < 0.5 { q } else if t < 2.0 / 3.0 { p + (q - p) * (2.0 / 3.0 - t) * 6.0 } else { p };
            (v * 255.0).round().clamp(0.0, 255.0) as u8
        };
        Rgb(f(h + 1.0 / 3.0), f(h), f(h - 1.0 / 3.0))
    }
    pub fn tint(self, tint: f64) -> Rgb {
        if tint == 0.0 { return self; }
        let (h, s, l) = self.to_hsl(); Rgb::from_hsl(h, s, if tint < 0.0 { l * (1.0 + tint) } else { l * (1.0 - tint) + tint })
    }
    pub fn mix(self, other: Rgb, t: f64) -> Rgb {
        let m = |a: u8, b: u8| (a as f64 + (b as f64 - a as f64) * t).round().clamp(0.0, 255.0) as u8;
        Rgb(m(self.0, other.0), m(self.1, other.1), m(self.2, other.2))
    }
}

#[derive(Clone, Debug)] pub struct Theme { pub colors: [Rgb; 12], pub major_latin: String, pub minor_latin: String, pub major_ea: String, pub minor_ea: String }
impl Default for Theme {
    fn default() -> Theme {
        const DEF: [u32; 12] = [0x000000,0xFFFFFF,0x44546A,0xE7E6E6,0x4472C4,0xED7D31,0xA5A5A5,0xFFC000,0x5B9BD5,0x70AD47,0x0563C1,0x954F72];
        Theme { colors: DEF.map(Rgb::from_u32), major_latin: "Calibri Light".into(), minor_latin: "Calibri".into(), major_ea: String::new(), minor_ea: String::new() }
    }
}
const SCHEME: [&str; 12] = ["dk1","lt1","dk2","lt2","accent1","accent2","accent3","accent4","accent5","accent6","hlink","folHlink"];
impl Theme {
    pub fn parse(xml: &str) -> Theme {
        let mut t = Theme::default(); let Ok(doc) = roxmltree::Document::parse_with_options(xml, crate::xml::OPTS) else { return t };
        for n in doc.descendants() {
            if is(n, "a", "clrScheme") {
                for c in elems(n) { if let (Some(i), Some(rgb)) = (SCHEME.iter().position(|s| *s == c.tag_name().name()), elems(c).next().and_then(|v| base_color(v, &t))) { t.colors[i] = rgb; } }
            } else if is(n, "a", "majorFont") || is(n, "a", "minorFont") {
                let latin = child(n, "a", "latin").and_then(|l| l.attribute("typeface")).unwrap_or("").to_string();
                let mut ea = child(n, "a", "ea").and_then(|l| l.attribute("typeface")).unwrap_or("").to_string();
                if ea.is_empty() { ea = elems(n).find(|f| is(*f, "a", "font") && f.attribute("script") == Some("Hans")).and_then(|f| f.attribute("typeface")).unwrap_or("").to_string(); }
                if n.tag_name().name() == "majorFont" { t.major_latin = latin; t.major_ea = ea; } else { t.minor_latin = latin; t.minor_ea = ea; }
            }
        }
        t
    }
    pub fn scheme(&self, name: &str) -> Option<Rgb> {
        Some(self.colors[match name { "dk1"|"tx1"|"dark1"|"text1"=>0,"lt1"|"bg1"|"light1"|"background1"=>1,"dk2"|"tx2"|"dark2"|"text2"=>2,"lt2"|"bg2"|"light2"|"background2"=>3,"accent1"=>4,"accent2"=>5,"accent3"=>6,"accent4"=>7,"accent5"=>8,"accent6"=>9,"hlink"|"hyperlink"=>10,"folHlink"|"followedHyperlink"=>11,_=>return None }])
    }
    pub fn excel(&self, i: usize) -> Option<Rgb> { Some(self.colors[match i { 0 => 1, 1 => 0, 2 => 3, 3 => 2, n if n < 12 => n, _ => return None }]) }
}

fn base_color(n: Node, theme: &Theme) -> Option<Rgb> {
    if prefix(n.tag_name().namespace()) != "a" { return None; }
    match n.tag_name().name() {
        "srgbClr" => n.attribute("val").and_then(Rgb::hex),
        "sysClr" => n.attribute("lastClr").and_then(Rgb::hex).or_else(|| Some(if n.attribute("val") == Some("window") { Rgb::WHITE } else { Rgb::BLACK })),
        "schemeClr" => n.attribute("val").and_then(|v| theme.scheme(v)), "prstClr" => n.attribute("val").and_then(preset),
        "scrgbClr" => { let g = |k| ((attr(n,"",k).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0)/100000.0).clamp(0.0,1.0).powf(1.0/2.2)*255.0).round() as u8; Some(Rgb(g("r"),g("g"),g("b"))) }
        "hslClr" => { let p = |k| attr(n,"",k).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0); Some(Rgb::from_hsl(p("hue")/60000.0/360.0, p("sat")/100000.0, p("lum")/100000.0)) }
        _ => None,
    }
}
fn preset(name: &str) -> Option<Rgb> {
    Some(Rgb::from_u32(match name { "black"=>0,"white"=>0xFFFFFF,"red"=>0xFF0000,"green"=>0x008000,"blue"=>0x0000FF,"yellow"=>0xFFFF00,"gray"|"grey"=>0x808080,"lightGray"|"ltGray"=>0xD3D3D3,"darkGray"|"dkGray"=>0xA9A9A9,"orange"=>0xFFA500,"purple"=>0x800080,"cyan"|"aqua"=>0x00FFFF,"magenta"|"fuchsia"=>0xFF00FF,_=>return None }))
}
pub fn highlight(name: &str) -> Option<Rgb> {
    Some(Rgb::from_u32(match name { "yellow"=>0xFFFF00,"green"=>0x00FF00,"cyan"=>0x00FFFF,"magenta"=>0xFF00FF,"blue"=>0x0000FF,"red"=>0xFF0000,"darkBlue"=>0x00008B,"darkCyan"=>0x008B8B,"darkGreen"=>0x006400,"darkMagenta"=>0x8B008B,"darkRed"=>0x8B0000,"darkYellow"=>0x808000,"darkGray"=>0xA9A9A9,"lightGray"=>0xD3D3D3,"black"=>0,"white"=>0xFFFFFF,_=>return None }))
}
pub fn indexed(i: usize, custom: &[Rgb]) -> Option<Rgb> {
    if let Some(&c) = custom.get(i) { return Some(c); }
    const P: [u32; 64] = [0x000000,0xFFFFFF,0xFF0000,0x00FF00,0x0000FF,0xFFFF00,0xFF00FF,0x00FFFF,0x000000,0xFFFFFF,0xFF0000,0x00FF00,0x0000FF,0xFFFF00,0xFF00FF,0x00FFFF,0x800000,0x008000,0x000080,0x808000,0x800080,0x008080,0xC0C0C0,0x808080,0x9999FF,0x993366,0xFFFFCC,0xCCFFFF,0x660066,0xFF8080,0x0066CC,0xCCCCFF,0x000080,0xFF00FF,0xFFFF00,0x00FFFF,0x800080,0x800000,0x008080,0x0000FF,0x00CCFF,0xCCFFFF,0xCCFFCC,0xFFFF99,0x99CCFF,0xFF99CC,0xCC99FF,0xFFCC99,0x3366FF,0x33CCCC,0x99CC00,0xFFCC00,0xFF9900,0xFF6600,0x666699,0x969696,0x003366,0x339966,0x003300,0x333300,0x993300,0x993366,0x333399,0x333333];
    match i { 0..=63 => Some(Rgb::from_u32(P[i])), 64 => Some(Rgb::BLACK), 65 => Some(Rgb::WHITE), _ => None }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn excel_tints() {
        let (c, near) = (Rgb::hex("4472C4").unwrap().tint(0.7999816888943144), |a: u8, b: u8| (a as i32 - b as i32).abs() <= 2);
        assert!(near(c.0, 0xD9) && near(c.1, 0xE1) && near(c.2, 0xF2) && Rgb::hex("FFFFFF").unwrap().tint(-0.1499984740745262) == Rgb(0xD9, 0xD9, 0xD9));
    }
    #[test] fn hex_forms() { assert_eq!((Rgb::hex("FF00FF00"), Rgb::hex("auto")), (Some(Rgb(0, 255, 0)), None)); }
}
