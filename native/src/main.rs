//! `office-preview`: turns Word documents and Excel workbooks into Tern view trees on disk.
//!
//! ```text
//! office-preview render <file> --cache <dir>   render (or reuse) and print {"ok":true,"dir":…,"meta":…}
//! office-preview css                           print the style sheet the plugin ships (office.css)
//! office-preview version
//! ```
//!
//! A render writes `<cache>/<key>/` with `meta.json`, one JSON file per part (a docx section of
//! the body, an xlsx row window) holding `{"node": <TSP node>, "images": [{file, mime}]}`, and
//! the extracted images under `img/`. The key hashes the canonical path, size, mtime and the
//! renderer version, so an edited file renders again and an unchanged one is read back as is.

mod color;
mod css;
mod docx;
mod edit;
mod media;
mod node;
mod out;
mod pkg;
mod xlsx;
mod xml;

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// Bumped whenever the output for the same input changes, so stale caches are not reused.
pub const RENDER_VERSION: u32 = 11;
/// v0.5.0 stored this value in every Excel draft's revision. A UI/cache upgrade isn't a file edit.
const SOURCE_STAMP_SCHEME: u32 = 3;
/// Cache entries kept; older ones are deleted after each fresh render.
const CACHE_KEEP: usize = 24;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.first().map(String::as_str) {
        Some("render") => cmd_render(&args[1..]),
        Some("modernize") if args.len() == 3 => match edit::legacy::modernize(Path::new(&args[1]), Path::new(&args[2])) {
            Ok(()) => { println!("{{\"ok\":true}}"); 0 }
            Err(e) => fail(&e),
        },
        Some("replace-office") if args.len() == 4 => match edit::advanced::replace(Path::new(&args[1]), Path::new(&args[2]), &args[3]) {
            Ok(()) => { println!("{{\"ok\":true}}"); 0 }
            Err(e) => {
                let code = if e == edit::advanced::STALE { "SOURCE_CHANGED" } else { "SAVE_FAILED" };
                println!("{}",json!({"ok":false,"error":e,"code":code})); 1
            }
        },
        Some(command @ ("inspect" | "save" | "inspect-word" | "save-word")) if args.len() == 2 => {
            let path = Path::new(&args[1]);
            let reply = match command {
                "inspect" => request().and_then(|req| edit::inspect(path, req)).map(|text| json!({"ok": true, "text": text})),
                "inspect-word" => request().and_then(|req| edit::word::inspect(path, req)).map(|text| json!({"ok": true, "text": text})),
                "save-word" => request().and_then(|req| edit::word::save(path, req)).map(|()| json!({"ok": true})),
                _ => request().and_then(|req| edit::save(path, req)).map(|()| json!({"ok": true})),
            };
            match reply {
                Ok(value) => { println!("{value}"); 0 }
                Err(error) => fail(&error),
            }
        }
        Some("css") => {
            print!("{}", css::stylesheet());
            0
        }
        Some("version") => {
            println!("office-preview {} (render {})", env!("CARGO_PKG_VERSION"), RENDER_VERSION);
            0
        }
        _ => {
            eprintln!("usage: office-preview render <file> --cache <dir> | inspect|save <xls|xlsx> | inspect-word|save-word <doc|docx> | modernize <doc|xls> <new.docx|xlsx> | replace-office <source> <generated> <sha256> | css | version");
            2
        }
    };
    std::process::exit(code);
}

fn cmd_render(args: &[String]) -> i32 {
    let mut file: Option<&str> = None;
    let mut cache: Option<&str> = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--cache" => cache = it.next().map(String::as_str),
            _ if file.is_none() => file = Some(a),
            _ => {}
        }
    }
    let (Some(file), Some(cache)) = (file, cache) else {
        return fail("usage: office-preview render <file> --cache <dir>");
    };
    match render(Path::new(file), Path::new(cache)) {
        Ok((dir, meta)) => {
            println!("{}", json!({ "ok": true, "dir": dir.to_string_lossy(), "meta": meta }));
            0
        }
        Err(e) => fail(&e),
    }
}

fn request<T: serde::de::DeserializeOwned>() -> Result<T, String> {
    serde_json::from_reader(std::io::stdin().lock()).map_err(|e| format!("编辑请求格式无效: {e}"))
}

fn fail(msg: &str) -> i32 {
    println!("{}", json!({ "ok": false, "error": msg }));
    1
}

/// Use the ZIP directory's member checksums for editable files: file size and
/// mtime alone can match a different version copied over the original.
fn source(path: &Path) -> Result<(String, Option<pkg::Package>), String> {
    let md = std::fs::metadata(&path).map_err(|e| format!("无法读取 {}: {e}", path.display()))?;
    if !md.is_file() {
        return Err(format!("{} 不是文件", path.display()));
    }
    let mtime = md
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let stamp = fnv1a(format!("{}\0{}\0{}\0{}", path.display(), md.len(), mtime, SOURCE_STAMP_SCHEME).as_bytes());
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("xlsx") || e.eq_ignore_ascii_case("docx")) {
        let package = pkg::Package::open(path)?;
        Ok((format!("{:016x}", package.revision_stamp(stamp)?), Some(package)))
    } else if edit::legacy::ext(path).is_some() {
        // Legacy containers have no ZIP directory CRC, so include the actual bytes.
        use std::{hash::{DefaultHasher, Hasher}, io::Read};
        if md.len() > 128*1024*1024 { return Err("旧版文件超过 128 MiB 安全上限".into()); }
        let mut f = std::fs::File::open(path).map_err(|e|e.to_string())?;
        let mut h = DefaultHasher::new();
        h.write_u64(stamp);
        let mut buf = [0u8; 64*1024];
        loop {
            let n = f.read(&mut buf).map_err(|e|e.to_string())?;
            if n == 0 { break; }
            h.write(&buf[..n]);
        }
        Ok((format!("{:016x}",h.finish()), None))
    } else {
        Ok((format!("{stamp:016x}"), None))
    }
}

pub(crate) fn revision(file: &Path) -> Result<String, String> {
    let path = std::fs::canonicalize(file).map_err(|e| format!("无法打开 {}: {e}", file.display()))?;
    source(&path).map(|s| s.0)
}

/// Renders `file` into the cache (or finds it there) and returns the entry's directory and meta.
pub fn render(file: &Path, cache: &Path) -> Result<(PathBuf, Value), String> {
    // Keep legacy content stable between fingerprinting and building its paragraph/cell map.
    let legacy = edit::legacy::ext(file).map(|ext|edit::legacy::locked(file,ext).map(|f|(ext,f))).transpose()?;
    let path = std::fs::canonicalize(file).map_err(|e| format!("无法打开 {}: {e}", file.display()))?;
    let (revision, package) = source(&path)?;
    let key = format!("v{RENDER_VERSION}-{revision}");
    let dir = cache.join(&key);
    let meta_path = dir.join("meta.json");
    if let Ok(text) = std::fs::read_to_string(&meta_path) {
        if let Ok(meta) = serde_json::from_str::<Value>(&text) {
            // Rewriting an empty marker need not change its timestamp on Windows.
            let _ = std::fs::File::options().write(true).create(true).truncate(false).open(dir.join(".used"))
                .and_then(|f| f.set_modified(std::time::SystemTime::now()));
            return Ok((dir, meta));
        }
    }

    std::fs::create_dir_all(cache).map_err(|e| format!("无法创建缓存目录 {}: {e}", cache.display()))?;
    let tmp = cache.join(format!(".{key}.{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(tmp.join("img")).map_err(|e| format!("无法写入缓存: {e}"))?;

    let result = render_into(&path, &tmp, package, &revision, legacy);
    let meta = match result {
        Ok(meta) => meta,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&tmp);
            return Err(e);
        }
    };
    std::fs::write(tmp.join("meta.json"), meta.to_string()).map_err(|e| format!("无法写入缓存: {e}"))?;
    let _ = std::fs::write(tmp.join(".used"), b"");
    let _ = std::fs::remove_dir_all(&dir);
    if std::fs::rename(&tmp, &dir).is_err() {
        // Another render of the same file won the race; use its result.
        let _ = std::fs::remove_dir_all(&tmp);
    }
    prune(cache, &key);
    Ok((dir, meta))
}

fn render_into(path: &Path, dir: &Path, package: Option<pkg::Package>, revision: &str, legacy: Option<(&str,std::fs::File)>) -> Result<Value, String> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut out = out::Out::new(dir.to_path_buf());
    let mut meta = if let Some((ext,file)) = legacy {
        edit::legacy::render(path, &file, ext, revision, &mut out)?
    } else {
        let mut package = match package { Some(p) => p, None => pkg::Package::open(path)? };
        match package.kind() {
            pkg::Kind::Docx => {
                let source = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("docx")).then_some((path, revision));
                docx::render(&mut package, &mut out, source)?
            }
            pkg::Kind::Xlsx => {
                let mut meta = xlsx::render(&mut package, &mut out)?;
                if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("xlsx")) {
                    match edit::eligible(path) {
                        Ok(()) => meta["revision"] = json!(revision),
                        Err(reason) => meta["readonlyReason"] = json!(reason),
                    }
                }
                meta
            }
        }
    };
    if let Value::Object(m) = &mut meta {
        m.insert("v".into(), json!(RENDER_VERSION));
        m.insert("name".into(), json!(name));
        m.insert("path".into(), json!(path.to_string_lossy()));
    }
    Ok(meta)
}

/// Deletes the least recently used cache entries beyond `CACHE_KEEP`, never `keep`.
fn prune(cache: &Path, keep: &str) {
    let Ok(entries) = std::fs::read_dir(cache) else { return };
    let mut dirs = Vec::new();
    for e in entries.flatten() {
        let name = e.file_name();
        let name = name.to_string_lossy();
        if name == keep || !e.file_type().is_ok_and(|ty| ty.is_dir()) {
            continue;
        }
        let p = e.path();
        if name.starts_with('.') {
            // A temporary directory of a render that died; old ones are garbage.
            let old = std::fs::metadata(&p)
                .and_then(|m| m.modified())
                .map(|t| t.elapsed().map(|d| d.as_secs() > 3600).unwrap_or(false))
                .unwrap_or(false);
            if old {
                let _ = std::fs::remove_dir_all(&p);
            }
            continue;
        }
        dirs.push(p);
    }
    if dirs.len() + 1 <= CACHE_KEEP {
        return;
    }
    // Most caches are below capacity. Only read the LRU markers when actually evicting.
    dirs.sort_by_cached_key(|p| std::cmp::Reverse(
        std::fs::metadata(p.join(".used")).and_then(|m| m.modified()).unwrap_or(UNIX_EPOCH)
    ));
    for p in dirs.into_iter().skip(CACHE_KEEP - 1) {
        let _ = std::fs::remove_dir_all(p);
    }
}

pub fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

#[cfg(test)]
mod cache_tests {
    use super::*;
    use std::{fs, time::Duration};

    #[test]
    fn reopening_a_preview_keeps_it_ahead_of_colder_entries() {
        let cache = std::env::temp_dir().join(format!("opv-lru-{}", std::process::id()));
        let _ = fs::remove_dir_all(&cache);
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/sample.xls");
        let (reopened, _) = render(&file, &cache).unwrap();
        let older = UNIX_EPOCH + Duration::from_secs(3600);
        fs::File::create(reopened.join(".used")).unwrap().set_modified(older).unwrap();
        for i in 0..CACHE_KEEP - 1 {
            let d = cache.join(format!("cold-{i}"));
            fs::create_dir(&d).unwrap();
            fs::File::create(d.join(".used")).unwrap().set_modified(older + Duration::from_secs(i as u64 + 1)).unwrap();
        }
        assert_eq!(render(&file, &cache).unwrap().0, reopened);
        fs::create_dir(cache.join("new-entry")).unwrap();
        prune(&cache, "new-entry");
        assert!(reopened.join("meta.json").is_file());
        assert!(!cache.join("cold-0").exists());
        fs::remove_dir_all(cache).unwrap();
    }
}
