use super::{ioerr, Res};
use std::{ffi::OsString, fs::{self, File, OpenOptions}, io, path::{Component, Path, PathBuf, Prefix}, sync::atomic::{AtomicU64, Ordering}};
use std::os::windows::{ffi::OsStrExt, fs::{MetadataExt, OpenOptionsExt}};

pub(super) fn name(path: &Path, ext: &str) -> Res<()> {
    if path.extension().and_then(|s| s.to_str()).is_none_or(|s| !s.eq_ignore_ascii_case(ext)) {
        return Err(format!("仅可编辑或另存为普通 .{ext} 文件"));
    }
    for c in path.components() {
        match c {
            Component::Prefix(p) if matches!(p.kind(), Prefix::DeviceNS(_) | Prefix::Verbatim(_)) => return Err("请选择普通文件路径".into()),
            Component::Normal(s) => {
                let s = s.to_string_lossy();
                let stem = s.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
                if s.ends_with([' ', '.']) || s.contains([':', '*', '?', '"', '<', '>', '|']) || s.chars().any(char::is_control)
                    || matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
                    || stem.strip_prefix("COM").or_else(|| stem.strip_prefix("LPT")).is_some_and(|v| matches!(v, "0"|"1"|"2"|"3"|"4"|"5"|"6"|"7"|"8"|"9"|"¹"|"²"|"³")) {
                    return Err("请选择普通文件路径（不支持设备或数据流）".into());
                }
            }
            _ => ()
        }
    }
    Ok(())
}

pub(super) fn source(path: &Path, ext: &str) -> Res<File> { name(path, ext)?; open_source(path, false) }

fn open_source(path: &Path, replacing: bool) -> Res<File> {
    let meta = fs::symlink_metadata(path).map_err(ioerr)?;
    if !meta.file_type().is_file() { return Err("仅可编辑普通文件，不支持链接或目录".into()); }
    if meta.file_attributes() & 0x400 != 0 { return Err("请先将链接或云占位文件复制到本地后再编辑".into()); }
    if meta.len() > 256 * 1024 * 1024 { return Err("文件超过 256 MiB 轻编辑上限，请使用 WPS 或 Office".into()); }
    OpenOptions::new().read(true).share_mode(if replacing { 5 } else { 1 }).open(path)
        .map_err(|e| format!("无法锁定源文件，请关闭占用它的程序后重试：{e}"))
}

pub(super) fn lock(source: &Path, ext: &str) -> Res<File> {
    name(source, ext)?;
    let source = fs::canonicalize(source).map_err(ioerr)?;
    let mut n = OsString::from(".");
    n.push(source.file_name().ok_or("源文件路径无效")?);
    n.push(".tern-edit.lock");
    OpenOptions::new().write(true).create_new(true).share_mode(0).custom_flags(0x04000000)
        .open(source.with_file_name(n))
        .map_err(|e| format!("无法取得保存锁（文件正被保存或目录不可写），请稍后重试或另存为：{e}"))
}

static TEMP_ID: AtomicU64 = AtomicU64::new(0);
pub(super) struct Temp { path: PathBuf, consumed: bool }
impl Drop for Temp { fn drop(&mut self) { if !self.consumed { let _ = fs::remove_file(&self.path); } } }

pub(super) fn temp(target: &Path) -> Res<(Temp, File)> {
    let mut opts = OpenOptions::new();
    opts.read(true).write(true).create_new(true).share_mode(0);
    loop {
        let path = target.with_file_name(format!(".tern-office-{}-{}.tmp", std::process::id(), TEMP_ID.fetch_add(1, Ordering::Relaxed)));
        match opts.open(&path) {
            Ok(f) => return Ok((Temp { path, consumed: false }, f)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("无法在目标目录创建临时文件：{e}")),
        }
    }
}

struct Recovery { dir: PathBuf, file: PathBuf }
impl Recovery {
    fn new(target: &Path) -> Res<Self> {
        loop {
            let dir = target.with_file_name(format!(".tern-office-recovery-{}-{}", std::process::id(), TEMP_ID.fetch_add(1, Ordering::Relaxed)));
            match fs::create_dir(&dir) {
                Ok(()) => return Ok(Self { file: dir.join(target.file_name().ok_or("源文件路径无效")?), dir }),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("无法准备原子替换的恢复目录：{e}")),
            }
        }
    }
}
impl Drop for Recovery { fn drop(&mut self) { let _ = fs::remove_dir(&self.dir); } }

pub(super) fn publish(mut temp: Temp, target: &Path, replace: bool, original: File, check: impl FnOnce() -> Res<()>) -> Res<()> {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    extern "system" {
        fn ReplaceFileW(old: *const u16, new: *const u16, backup: *const u16, flags: u32, exclude: *mut c_void, reserved: *mut c_void) -> i32;
        fn MoveFileExW(old: *const u16, new: *const u16, flags: u32) -> i32;
    }
    let wide = |p: &Path| -> Res<Vec<u16>> {
        let parent = p.parent().filter(|s| !s.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let p = fs::canonicalize(parent).map_err(ioerr)?.join(p.file_name().ok_or("文件路径无效")?);
        Ok(p.as_os_str().encode_wide().chain(Some(0)).collect())
    };
    let (from, to) = (wide(&temp.path)?, wide(target)?);
    if replace {
        let backup = Recovery::new(target)?;
        let recovery = wide(&backup.file)?;
        let permit = open_source(target, true)?;
        check()?;
        drop(original);
        let ok = unsafe { ReplaceFileW(to.as_ptr(), from.as_ptr(), recovery.as_ptr(), 0, std::ptr::null_mut(), std::ptr::null_mut()) };
        let err = (ok == 0).then(io::Error::last_os_error);
        drop(permit);
        if let Some(e) = err {
            if e.raw_os_error() == Some(1177) && unsafe { MoveFileExW(recovery.as_ptr(), to.as_ptr(), 8) } == 0 {
                return Err(format!("无法完成替换；原文件保存在 {}，请先恢复该文件：{e}", backup.file.display()));
            }
            return Err(format!("未能原子替换源文件，请关闭 WPS/Office 或另存为：{e}"));
        }
        let _ = fs::remove_file(&backup.file);
    } else {
        check()?;
        if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 8) } == 0 {
            return Err(format!("另存为失败（不会覆盖已有文件），请选择新的文件名：{}", io::Error::last_os_error()));
        }
    }
    temp.consumed = true;
    Ok(())
}
