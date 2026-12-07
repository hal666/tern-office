//! Writes rendered cache files: parts (`<name>.json`) and pictures (`img/<n>.<ext>`).

use crate::{media, node::{self, Node}, pkg::Package};
use std::{collections::HashMap, path::PathBuf};

#[derive(Clone, Debug)]
pub struct Media { pub file: String, pub w: u32, pub h: u32 }

pub struct Out {
    dir: PathBuf,
    media: HashMap<String, Result<Media, String>>,
    mimes: HashMap<String, &'static str>,
    next: usize,
}

impl Out {
    pub fn new(dir: PathBuf) -> Out { Out { dir, media: HashMap::new(), mimes: HashMap::new(), next: 0 } }

    pub fn media(&mut self, pkg: &mut Package, part: &str) -> Result<Media, String> {
        if let Some(m) = self.media.get(part) { return m.clone(); }
        let res = match pkg.bytes(part) {
            None => Err("图片缺失".into()),
            Some(bytes) => match media::prepare(bytes) {
                Err(why) => Err(why.into()),
                Ok(pic) => {
                    self.next += 1;
                    let file = format!("img/{}.{}", self.next, pic.ext);
                    match std::fs::write(self.dir.join(&file), &pic.bytes) {
                        Ok(()) => { self.mimes.insert(file.clone(), pic.mime); Ok(Media { file, w: pic.w, h: pic.h }) }
                        Err(e) => Err(format!("写入图片失败: {e}")),
                    }
                }
            },
        };
        self.media.insert(part.into(), res.clone());
        res
    }

    pub fn write_part(&self, name: &str, node: Node) -> Result<(), String> {
        let mut json = String::with_capacity(64 * 1024);
        json.push_str("{\"node\":");
        let mut images = Vec::new();
        node.write_json(&mut json, &mut images);
        self.finish_part(name, &mut json, images)
    }

    pub fn write_part_buf(&self, name: &str, images: &[String], json: &mut String, write_node: impl FnOnce(&mut String)) -> Result<(), String> {
        json.clear();
        json.push_str("{\"node\":");
        write_node(json);
        self.finish_part(name, json, images.iter().map(String::as_str).collect())
    }

    fn finish_part(&self, name: &str, json: &mut String, mut images: Vec<&str>) -> Result<(), String> {
        if images.is_empty() {
            json.push_str(",\"images\":[]}");
        } else {
            json.push_str(",\"images\":[");
            images.sort_unstable();
            images.dedup();
            for (i, file) in images.into_iter().enumerate() {
                if i != 0 { json.push(','); }
                json.push_str(r#"{"file":"#); node::push_json_str(json, file);
                json.push_str(r#","mime":"#); node::push_json_str(json, self.mimes.get(file).copied().unwrap_or("image/png"));
                json.push('}');
            }
            json.push_str("]}");
        }
        std::fs::write(self.dir.join(format!("{name}.json")), json.as_bytes()).map_err(|e| format!("无法写入缓存: {e}"))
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
        let node = Node::el("div").child(img("img/2.png")).child(Node::el("span").child(img("img/10.jpg")).child(img("img/2.png")));
        out.write_part("part-0", node).unwrap();
        let part: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("part-0.json")).unwrap()).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(part["images"], serde_json::json!([{ "file": "img/10.jpg", "mime": "image/jpeg" }, { "file": "img/2.png", "mime": "image/png" }]));
    }
}
