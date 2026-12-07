//! TSP view nodes (`{k, p, c}`) as compact JSON, matching Tern's `tern.ui` shape.

use serde_json::Value;
use std::fmt::Write;

#[derive(Debug, Clone)]
pub enum Prop { Str(String), Static(&'static str), Bool(bool), Num(f64), Raw(&'static str), Val(Value) }
impl From<String> for Prop { fn from(s: String) -> Self { Self::Str(s) } }
impl From<&str> for Prop { fn from(s: &str) -> Self { Self::Str(s.into()) } }
impl From<bool> for Prop { fn from(b: bool) -> Self { Self::Bool(b) } }
impl From<f64> for Prop { fn from(n: f64) -> Self { Self::Num(n) } }
impl From<Value> for Prop { fn from(v: Value) -> Self { Self::Val(v) } }

impl Prop {
    pub fn as_str(&self) -> Option<&str> {
        match self { Self::Str(s) => Some(s), Self::Static(s) => Some(s), Self::Val(v) => v.as_str(), _ => None }
    }
    fn write_json(&self, out: &mut String) {
        match self {
            Self::Str(s) => push_json_str(out, s), Self::Static(s) => push_json_str(out, s),
            Self::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Self::Num(n) => { let _ = write!(out, "{n:?}"); }
            Self::Raw(j) => out.push_str(j), Self::Val(v) => out.push_str(&v.to_string()),
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct Node { pub kind: &'static str, pub props: Vec<(&'static str, Prop)>, pub children: Vec<Node> }

impl Node {
    pub fn el(tag: &'static str) -> Node { Node { kind: "el", props: vec![("tag", Prop::Static(tag))], children: Vec::new() } }
    pub fn kind(kind: &'static str) -> Node { Node { kind, props: Vec::new(), children: Vec::new() } }
    pub fn get(&self, key: &str) -> Option<&Prop> { self.props.iter().find(|(k, _)| *k == key).map(|(_, v)| v) }
    pub fn set(&mut self, key: &'static str, v: Prop) {
        if let Some(p) = self.props.iter_mut().find(|(k, _)| *k == key) { p.1 = v; } else { self.props.push((key, v)); }
    }
    pub fn class(mut self, class: &str) -> Node { self.set_class(class); self }
    pub fn set_class(&mut self, class: &str) { let c = class.trim(); if !c.is_empty() { self.set("class", Prop::Str(c.into())); } }
    pub fn text(mut self, text: impl Into<String>) -> Node { let t = text.into(); if !t.is_empty() { self.set("text", Prop::Str(t)); } self }
    pub fn prop(mut self, key: &'static str, v: impl Into<Prop>) -> Node { self.set(key, v.into()); self }
    pub fn raw_prop(mut self, key: &'static str, json: &'static str) -> Node { self.set(key, Prop::Raw(json)); self }
    pub fn child(mut self, c: Node) -> Node { self.children.push(c); self }
    pub fn push(&mut self, c: Node) { self.children.push(c); }
    pub fn weight(&self) -> usize { 1 + self.children.iter().map(Node::weight).sum::<usize>() }

    pub fn write_json<'a>(&'a self, out: &mut String, images: &mut Vec<&'a str>) {
        out.push_str(r#"{"k":""#); out.push_str(self.kind); out.push('"');
        if !self.props.is_empty() {
            out.push_str(r#","p":{"#);
            for (i, (k, v)) in self.props.iter().enumerate() {
                if i != 0 { out.push(','); }
                out.push('"'); out.push_str(k); out.push_str(r#"":"#);
                v.write_json(out);
                if self.kind == "image" && *k == "src" { if let Some(s) = v.as_str() { images.push(s); } }
            }
            out.push('}');
        }
        if !self.children.is_empty() {
            out.push_str(r#","c":["#);
            for (i, c) in self.children.iter().enumerate() { if i != 0 { out.push(','); } c.write_json(out, images); }
            out.push(']');
        }
        out.push('}');
    }

    #[cfg(test)]
    pub fn to_json(&self) -> String { let (mut s, mut imgs) = (String::new(), Vec::new()); self.write_json(&mut s, &mut imgs); s }
    #[cfg(test)]
    pub fn into_value(self) -> Value { serde_json::from_str(&self.to_json()).expect("valid node json") }
}

pub fn push_json_str(out: &mut String, s: &str) {
    out.push('"');
    let mut start = 0;
    for (i, b) in s.bytes().enumerate() {
        let esc = match b {
            b'"' => "\\\"", b'\\' => "\\\\", b'\n' => "\\n", b'\r' => "\\r", b'\t' => "\\t", 0x08 => "\\b", 0x0c => "\\f",
            0..=0x1f => { out.push_str(&s[start..i]); let _ = write!(out, "\\u{b:04x}"); start = i + 1; continue; }
            _ => continue,
        };
        out.push_str(&s[start..i]); out.push_str(esc); start = i + 1;
    }
    out.push_str(&s[start..]); out.push('"');
}

pub fn image(src: &str, w: f64, h: f64, alt: &str) -> Node {
    let mut n = Node::kind("image").prop("src", src);
    if w > 0.0 { n = n.prop("w", w.round()); }
    if h > 0.0 { n = n.prop("h", h.round()); }
    if !alt.is_empty() { n = n.prop("alt", alt); }
    n
}
pub fn placeholder(label: &str) -> Node { Node::el("span").class("ph").text(label) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn empty_parts_are_dropped() {
        assert_eq!(Node::kind("row").to_json(), r#"{"k":"row"}"#);
        assert_eq!(Node::el("div").class(" ").text("").to_json(), r#"{"k":"el","p":{"tag":"div"}}"#);
        assert_eq!(Node::el("div").class("w16 gs2").child(Node::el("span").text("x")).to_json(), r#"{"k":"el","p":{"tag":"div","class":"w16 gs2"},"c":[{"k":"el","p":{"tag":"span","text":"x"}}]}"#);
    }
}
