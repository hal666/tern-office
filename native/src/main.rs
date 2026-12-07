//! `office-preview`: renders Word/Excel to Tern view JSON and performs safe light edits.

mod color; mod css; mod docx; mod edit; mod media; mod node; mod out; mod pkg; mod xlsx; mod xml;

use serde_json::{json, Value};
use std::{path::{Path, PathBuf}, time::UNIX_EPOCH};

pub const RENDER_VERSION: u32 = 11;
const SOURCE_STAMP_SCHEME: u32 = 3;
const CACHE_KEEP: usize = 24;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.first().map(String::as_str) {
        Some("render") => cmd_render(&args[1..]),
        Some("modernize") if args.len() == 3 => match edit::legacy::modernize(Path::new(&args[1]), Path::new(&args[2])) {
            Ok(()) => { println!("{{\"ok\":true}}"); 0 } Err(e) => fail(&e),
        },
        Some("replace-office") if args.len() == 4 => match edit::advanced::replace(Path::new(&args[1]), Path::new(&args[2]), &args[3]) {
            Ok(()) => { println!("{{\"ok\":true}}"); 0 }
            Err(e) => { println!("{}", json!({"ok":false,"error":e,"code":if e == edit::advanced::STALE { "SOURCE_CHANGED" } else { "SAVE_FAILED" }})); 1 }
        },
        Some(cmd @ ("inspect" | "save" | "inspect-word" | "save-word")) if args.len() == 2 => {
            let p = Path::new(&args[1]);
            let reply = match cmd {
                "inspect" => request().and_then(|r| edit::inspect(p, r)).map(|text| json!({"ok": true, "text": text})),
                "inspect-word" => request().and_then(|r| edit::word::inspect(p, r)).map(|text| json!({"ok": true, "text": text})),
                "save-word" => request().and_then(|r| edit::word::save(p, r)).map(|()| json!({"ok": true})),
                _ => request().and_then(|r| edit::save(p, r)).map(|()| json!({"ok": true})),
            };
            match reply { Ok(v) => { println!("{v}"); 0 } Err(e) => fail(&e) }
        }
        Some("css") => { print!("{}", css::stylesheet()); 0 }
        Some("version") => { println!("office-preview {} (render {})", env!("CARGO_PKG_VERSION"), RENDER_VERSION); 0 }
        _ => { eprintln!("usage: office-preview render <file> --cache <dir> | inspect|save <xls|xlsx> | inspect-word|save-word <doc|docx> | modernize <doc|xls> <new.docx|xlsx> | replace-office <source> <generated> <sha256> | css | version"); 2 }
    };
    std::process::exit(code);
}

fn cmd_render(args: &[String]) -> i32 {
    let (mut file, mut cache, mut it) = (None, None, args.iter());
    while let Some(a) = it.next() { match a.as_str() { "--cache" => cache = it.next().map(String::as_str), _ if file.is_none() => file = Some(a.as_str()), _ => {} } }
    let (Some(file), Some(cache)) = (file, cache) else { return fail("usage: office-preview render <file> --cache <dir>"); };
    match render_raw(Path::new(file), Path::new(cache)) {
        Ok((dir, meta_json)) => {
            let mut out = String::with_capacity(meta_json.len() + 128);
            out.push_str(r#"{"ok":true,"dir":"#); node::push_json_str(&mut out, &dir.to_string_lossy());
            out.push_str(r#","meta":"#); out.push_str(&meta_json); out.push('}');
            println!("{out}"); 0
        }
        Err(e) => fail(&e),
    }
}

fn request<T: serde::de::DeserializeOwned>() -> Result<T, String> { serde_json::from_reader(std::io::stdin().lock()).map_err(|e| format!("编辑请求格式无效: {e}")) }
fn fail(msg: &str) -> i32 { println!("{}", json!({ "ok": false, "error": msg })); 1 }

pub(crate) fn stat_stamp(path: &Path) -> Result<(u64, u64), String> {
    let md = std::fs::metadata(path).map_err(|e| format!("无法读取 {}: {e}", path.display()))?;
    if !md.is_file() { return Err(format!("{} 不是文件", path.display())); }
    let mtime = md.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
    Ok((fnv1a(format!("{}\0{}\0{}\0{}", path.display(), md.len(), mtime, SOURCE_STAMP_SCHEME).as_bytes()), md.len()))
}

fn source(path: &Path) -> Result<(String, Option<pkg::RawPackage>), String> {
    let (stamp, len) = stat_stamp(path)?;
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("xlsx") || e.eq_ignore_ascii_case("docx")) {
        let raw = pkg::RawPackage::open(path)?;
        Ok((format!("{:016x}", raw.revision_stamp(stamp)?), Some(raw)))
    } else if edit::legacy::ext(path).is_some() {
        use std::{hash::{DefaultHasher, Hasher}, io::Read};
        if len > 128 * 1024 * 1024 { return Err("旧版文件超过 128 MiB 安全上限".into()); }
        let (mut f, mut h, mut buf) = (std::fs::File::open(path).map_err(|e| e.to_string())?, DefaultHasher::new(), [0u8; 64 * 1024]);
        h.write_u64(stamp);
        loop { let n = f.read(&mut buf).map_err(|e| e.to_string())?; if n == 0 { break; } h.write(&buf[..n]); }
        Ok((format!("{:016x}", h.finish()), None))
    } else { Ok((format!("{stamp:016x}"), None)) }
}

pub(crate) fn revision(file: &Path) -> Result<String, String> { source(&std::fs::canonicalize(file).map_err(|e| format!("无法打开 {}: {e}", file.display()))?).map(|s| s.0) }
#[cfg(test)] pub fn render(file: &Path, cache: &Path) -> Result<(PathBuf, Value), String> { let (dir, t) = render_raw(file, cache)?; Ok((dir, serde_json::from_str(&t).map_err(|e| e.to_string())?)) }

fn render_raw(file: &Path, cache: &Path) -> Result<(PathBuf, String), String> {
    let legacy = edit::legacy::ext(file).map(|ext| edit::legacy::locked(file, ext).map(|f| (ext, f))).transpose()?;
    let path = std::fs::canonicalize(file).map_err(|e| format!("无法打开 {}: {e}", file.display()))?;
    let (revision, raw_pkg) = source(&path)?;
    let key = format!("v{RENDER_VERSION}-{revision}");
    let dir = cache.join(&key);
    if let Ok(text) = std::fs::read_to_string(dir.join("meta.json")) {
        if serde_json::from_str::<serde::de::IgnoredAny>(&text).is_ok() {
            let _ = std::fs::File::options().write(true).create(true).truncate(false).open(dir.join(".used")).and_then(|f| f.set_modified(std::time::SystemTime::now()));
            return Ok((dir, text));
        }
    }
    std::fs::create_dir_all(cache).map_err(|e| format!("无法创建缓存目录 {}: {e}", cache.display()))?;
    let tmp = cache.join(format!(".{key}.{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(tmp.join("img")).map_err(|e| format!("无法写入缓存: {e}"))?;
    let meta = match render_into(&path, &tmp, raw_pkg, &revision, legacy) {
        Ok(m) => m, Err(e) => { let _ = std::fs::remove_dir_all(&tmp); return Err(e); }
    };
    let meta_json = meta.to_string();
    std::fs::write(tmp.join("meta.json"), &meta_json).map_err(|e| format!("无法写入缓存: {e}"))?;
    let _ = std::fs::write(tmp.join(".used"), b"");
    let _ = std::fs::remove_dir_all(&dir);
    if std::fs::rename(&tmp, &dir).is_err() { let _ = std::fs::remove_dir_all(&tmp); }
    prune(cache, &key);
    Ok((dir, meta_json))
}

fn render_into(path: &Path, dir: &Path, raw: Option<pkg::RawPackage>, revision: &str, legacy: Option<(&str, std::fs::File)>) -> Result<Value, String> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut out = out::Out::new(dir.to_path_buf());
    let mut meta = if let Some((ext, file)) = legacy {
        edit::legacy::render(path, &file, ext, revision, &mut out)?
    } else {
        let mut package = match raw { Some(r) => r.init()?, None => pkg::Package::open(path)? };
        match package.kind() {
            pkg::Kind::Docx => docx::render(&mut package, &mut out, path.extension().is_some_and(|e| e.eq_ignore_ascii_case("docx")).then_some((path, revision)))?,
            pkg::Kind::Xlsx => {
                let mut meta = xlsx::render(&mut package, &mut out)?;
                if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("xlsx")) {
                    match edit::eligible_pkg(path, &mut package) { Ok(()) => meta["revision"] = json!(revision), Err(r) => meta["readonlyReason"] = json!(r) }
                }
                meta
            }
        }
    };
    if let Value::Object(m) = &mut meta {
        m.insert("v".into(), json!(RENDER_VERSION)); m.insert("name".into(), json!(name)); m.insert("path".into(), json!(path.to_string_lossy()));
    }
    Ok(meta)
}

fn prune(cache: &Path, keep: &str) {
    let Ok(entries) = std::fs::read_dir(cache) else { return };
    let mut dirs = Vec::new();
    for e in entries.flatten() {
        let name = e.file_name(); let name = name.to_string_lossy();
        if name == keep || !e.file_type().is_ok_and(|ty| ty.is_dir()) { continue; }
        let p = e.path();
        if name.starts_with('.') {
            if std::fs::metadata(&p).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|d| d.as_secs() > 3600)) { let _ = std::fs::remove_dir_all(&p); }
            continue;
        }
        dirs.push(p);
    }
    if dirs.len() + 1 <= CACHE_KEEP { return; }
    dirs.sort_by_cached_key(|p| std::cmp::Reverse(std::fs::metadata(p.join(".used")).and_then(|m| m.modified()).unwrap_or(UNIX_EPOCH)));
    for p in dirs.into_iter().skip(CACHE_KEEP - 1) { let _ = std::fs::remove_dir_all(p); }
}

pub fn fnv1a(bytes: &[u8]) -> u64 { bytes.iter().fold(0xcbf29ce484222325u64, |h, &b| (h ^ b as u64).wrapping_mul(0x100000001b3)) }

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
            let d = cache.join(format!("cold-{i}")); fs::create_dir(&d).unwrap();
            fs::File::create(d.join(".used")).unwrap().set_modified(older + Duration::from_secs(i as u64 + 1)).unwrap();
        }
        assert_eq!(render(&file, &cache).unwrap().0, reopened);
        fs::create_dir(cache.join("new-entry")).unwrap();
        prune(&cache, "new-entry");
        assert!(reopened.join("meta.json").is_file() && !cache.join("cold-0").exists());
        fs::remove_dir_all(cache).unwrap();
    }
}
