//! Writes a render's files: parts (`<name>.json`) and pictures (`img/<n>.<ext>`).

use crate::media;
use crate::node::Node;
use crate::pkg::Package;
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;

/// A picture written to the cache, as renderers reference it.
#[derive(Clone, Debug)]
pub struct Media {
    /// Cache-relative file (`img/3.png`), the `src` of an `image` node.
    pub file: String,
    /// Natural size in px (0 when unknown, e.g. SVG).
    pub w: u32,
    pub h: u32,
}

#[derive(Serialize)]
struct ImageRef<'a> {
    file: &'a str,
    mime: &'static str,
}

fn part_buffer() -> String {
    let mut json = String::with_capacity(64 * 1024);
    json.push_str("{\"node\":");
    json
}

pub struct Out {
    dir: PathBuf,
    /// Part name → written picture, or the reason it can't be shown.
    media: HashMap<String, Result<Media, String>>,
    mimes: HashMap<String, &'static str>,
    next: usize,
}

impl Out {
    pub fn new(dir: PathBuf) -> Out {
        Out { dir, media: HashMap::new(), mimes: HashMap::new(), next: 0 }
    }

    /// Extracts picture part `part` once and returns where it was written, or why it wasn't.
    pub fn media(&mut self, pkg: &mut Package, part: &str) -> Result<Media, String> {
        if let Some(m) = self.media.get(part) {
            return m.clone();
        }
        let res = match pkg.bytes(part) {
            None => Err("图片缺失".to_string()),
            Some(bytes) => match media::prepare(bytes) {
                Err(why) => Err(why.to_string()),
                Ok(pic) => {
                    self.next += 1;
                    let file = format!("img/{}.{}", self.next, pic.ext);
                    match std::fs::write(self.dir.join(&file), &pic.bytes) {
                        Ok(()) => {
                            self.mimes.insert(file.clone(), pic.mime);
                            Ok(Media { file, w: pic.w, h: pic.h })
                        }
                        Err(e) => Err(format!("写入图片失败: {e}")),
                    }
                }
            },
        };
        self.media.insert(part.to_string(), res.clone());
        res
    }

    /// Writes part `name` (`part-0`, `s1-3`) as `{"node": …, "images": [{file, mime}]}`.
    pub fn write_part(&self, name: &str, node: Node) -> Result<(), String> {
        let mut json = part_buffer().into_bytes();
        serde_json::to_writer(&mut json, &node).expect("nodes contain only JSON values");
        let mut images = Vec::new();
        collect_images(&node, &mut images);
        self.finish_part(name, json, images)
    }

    /// The grid writer appends its node directly into the part buffer, after the envelope prefix.
    pub fn write_part_raw(
        &self, name: &str, images: &[String], write_node: impl FnOnce(&mut String),
    ) -> Result<(), String> {
        let mut json = part_buffer();
        write_node(&mut json);
        self.finish_part(name, json.into_bytes(), images.iter().map(String::as_str).collect())
    }

    fn finish_part(&self, name: &str, mut json: Vec<u8>, mut images: Vec<&str>) -> Result<(), String> {
        if images.is_empty() {
            json.extend_from_slice(b",\"images\":[]}");
        } else {
            json.extend_from_slice(b",\"images\":[");
            images.sort_unstable();
            images.dedup();
            for (i, file) in images.into_iter().enumerate() {
                if i != 0 {
                    json.push(b',');
                }
                let entry = ImageRef { file, mime: self.mimes.get(file).copied().unwrap_or("image/png") };
                serde_json::to_writer(&mut json, &entry).expect("image references contain only strings");
            }
            json.extend_from_slice(b"]}");
        }
        std::fs::write(self.dir.join(format!("{name}.json")), json).map_err(|e| format!("无法写入缓存: {e}"))
    }
}

fn collect_images<'a>(n: &'a Node, out: &mut Vec<&'a str>) {
    if n.kind == "image" {
        if let Some(s) = n.props.get("src").and_then(|v| v.as_str()) {
            out.push(s);
        }
    }
    for c in &n.children {
        collect_images(c, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn part_lists_only_referenced_images_in_file_order() {
        let dir = std::env::temp_dir().join(format!("opv-part-images-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut out = Out::new(dir.clone());
        out.mimes.insert("img/10.jpg".into(), "image/jpeg");
        out.mimes.insert("img/3.gif".into(), "image/gif");
        let img = |file| crate::node::image(file, 0.0, 0.0, "");
        let node = Node::el("div").child(img("img/2.png"))
            .child(Node::el("span").child(img("img/10.jpg")).child(img("img/2.png")));
        out.write_part("part-0", node).unwrap();
        let part: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("part-0.json")).unwrap()).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(part["images"], serde_json::json!([
            { "file": "img/10.jpg", "mime": "image/jpeg" },
            { "file": "img/2.png", "mime": "image/png" }
        ]));
    }
}
