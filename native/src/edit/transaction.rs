use super::{ioerr,Res};
use std::{ffi::OsString, fs::{self,File,OpenOptions}, io, path::{Path,PathBuf}, sync::atomic::{AtomicU64,Ordering}};
#[cfg(windows)] use std::os::windows::{ffi::OsStrExt, fs::{MetadataExt, OpenOptionsExt}};

pub(super) fn name(path: &Path, ext: &str) -> Res<()> {
    if path.extension().and_then(|s|s.to_str()).is_none_or(|s| !s.eq_ignore_ascii_case(ext)) {
        return Err(format!("仅可编辑或另存为普通 .{ext} 文件"));
    }
    #[cfg(windows)] {
        use std::path::{Component,Prefix};
        for c in path.components() {
            match c {
                Component::Prefix(p) if matches!(p.kind(), Prefix::DeviceNS(_) | Prefix::Verbatim(_)) => return Err("请选择普通文件路径".into()),
                Component::Normal(s) => {
                    let s = s.to_string_lossy();
                    let stem = s.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
                    if s.ends_with([' ','.']) || s.contains([':', '*', '?', '"', '<', '>', '|']) || s.chars().any(char::is_control)
                        || matches!(stem.as_str(),"CON"|"PRN"|"AUX"|"NUL"|"CONIN$"|"CONOUT$")
                        || stem.strip_prefix("COM").or_else(||stem.strip_prefix("LPT")).is_some_and(|v|matches!(v,"0"|"1"|"2"|"3"|"4"|"5"|"6"|"7"|"8"|"9"|"¹"|"²"|"³")) {
                        return Err("请选择普通文件路径（不支持设备或数据流）".into());
                    }
                }
                _ => ()
            }
        }
    }
    Ok(())
}
pub(super) fn source(path: &Path, ext: &str) -> Res<File> {
    name(path,ext)?;
    open_source(path,false)
}
fn open_source(path: &Path, replacing: bool) -> Res<File> {
    let meta = fs::symlink_metadata(path).map_err(ioerr)?;
    if !meta.file_type().is_file() { return Err("仅可编辑普通文件，不支持链接或目录".into()); }
    #[cfg(windows)] if meta.file_attributes() & 0x400 != 0 { return Err("请先将链接或云占位文件复制到本地后再编辑".into()); }
    if meta.len() > 256*1024*1024 { return Err("文件超过 256 MiB 轻编辑上限，请使用 WPS 或 Office".into()); }
    let mut options = OpenOptions::new();
    options.read(true);
    // FILE_SHARE_READ; only in-place ReplaceFileW also needs FILE_SHARE_DELETE.
    // Denying WRITE conflicts with both existing and future write handles.
    #[cfg(windows)] options.share_mode(if replacing { 1|4 } else { 1 });
    #[cfg(not(windows))] let _ = replacing;
    options.open(path).map_err(|e| format!("无法锁定源文件，请关闭占用它的程序后重试：{e}"))
}

// Only for in-place saves. The shared-delete handle required by ReplaceFileW cannot by
// itself serialize two of our writers; an exclusive, deterministic sibling does that.
// Windows removes it on last close, also after a process crash. Save As never needs a
// writable source directory, and its source handle denies rename for the entire operation.
pub(super) struct Lock { _file: File, #[cfg(not(windows))] path: PathBuf }
#[cfg(not(windows))] impl Drop for Lock { fn drop(&mut self) { let _ = fs::remove_file(&self.path); } }
pub(super) fn lock(source: &Path, ext: &str) -> Res<Lock> {
    name(source,ext)?;
    let source = fs::canonicalize(source).map_err(ioerr)?;
    let mut name = OsString::from(".");
    name.push(source.file_name().ok_or("源文件路径无效")?);
    name.push(".tern-edit.lock");
    let path = source.with_file_name(name);
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(windows)] opts.share_mode(0).custom_flags(0x04000000); // FILE_FLAG_DELETE_ON_CLOSE
    let file = opts.open(&path).map_err(|e| format!("无法取得保存锁（文件正被保存或目录不可写），请稍后重试或另存为：{e}"))?;
    Ok(Lock { _file: file, #[cfg(not(windows))] path })
}
static TEMP_ID: AtomicU64 = AtomicU64::new(0);
pub(super) struct Temp { path: PathBuf, consumed: bool }
impl Drop for Temp { fn drop(&mut self) { if !self.consumed { let _ = fs::remove_file(&self.path); } } }
pub(super) fn temp(target: &Path) -> Res<(Temp,File)> {
    let mut opts = OpenOptions::new();
    opts.read(true).write(true).create_new(true);
    #[cfg(windows)] opts.share_mode(0);
    #[cfg(unix)] { use std::os::unix::fs::OpenOptionsExt; opts.mode(0o600); }
    loop {
        let n = TEMP_ID.fetch_add(1,Ordering::Relaxed);
        let path = target.with_file_name(format!(".tern-office-{}-{n}.tmp",std::process::id()));
        match opts.open(&path) {
            Ok(f) => return Ok((Temp { path, consumed: false }, f)),
            Err(e) if e.kind()==io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("无法在目标目录创建临时文件：{e}"))
        }
    }
}
pub(super) fn permissions(_src: &File, _dst: &File) -> Res<()> {
    // ReplaceFileW merges the destination security descriptor and other file metadata.
    #[cfg(not(windows))] _dst.set_permissions(_src.metadata().map_err(ioerr)?.permissions()).map_err(ioerr)?;
    Ok(())
}
// Supplying no backup to ReplaceFileW can *delete the original* on error 1176.
// Reserve a fresh directory (never an existing user's backup path) for the kernel's
// recovery name. On error 1177 restore without clobber; if restoration is impossible
// leave the original accessible at the exact path reported to the user.
#[cfg(windows)]
struct Recovery { dir: PathBuf, file: PathBuf }
#[cfg(windows)]
impl Recovery {
    fn new(target: &Path) -> Res<Self> {
        loop {
            let n = TEMP_ID.fetch_add(1,Ordering::Relaxed);
            let dir = target.with_file_name(format!(".tern-office-recovery-{}-{n}",std::process::id()));
            match fs::create_dir(&dir) {
                Ok(()) => return Ok(Self { file: dir.join(target.file_name().ok_or("源文件路径无效")?),dir }),
                Err(e) if e.kind()==io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("无法准备原子替换的恢复目录：{e}")),
            }
        }
    }
}
#[cfg(windows)] impl Drop for Recovery { fn drop(&mut self) { let _ = fs::remove_dir(&self.dir); } }

pub(super) fn publish(mut temp: Temp, target: &Path, replace: bool, original: File, check: impl FnOnce()->Res<()>) -> Res<()> {
    #[cfg(windows)] {
        use std::ffi::c_void;
        #[link(name="kernel32")]
        extern "system" {
            fn ReplaceFileW(old:*const u16, new:*const u16, backup:*const u16, flags:u32, exclude:*mut c_void, reserved:*mut c_void) -> i32;
            fn MoveFileExW(old:*const u16, new:*const u16, flags:u32) -> i32;
        }
        let wide = |p: &Path| -> Res<Vec<u16>> {
            // Get extended-length paths, including for targets that don't exist yet.
            let parent = p.parent().filter(|s|!s.as_os_str().is_empty()).unwrap_or(Path::new("."));
            let p = fs::canonicalize(parent).map_err(ioerr)?.join(p.file_name().ok_or("文件路径无效")?);
            Ok(p.as_os_str().encode_wide().chain(Some(0)).collect())
        };
        let from = wide(&temp.path)?;
        let to = wide(target)?;
        if replace {
            let backup = Recovery::new(target)?;
            let recovery = wide(&backup.file)?;
            // Deny both writes and deletion while inspecting/writing/checking the source.
            // Briefly overlap two read handles and release only the DELETE exclusion for
            // ReplaceFileW; the sibling lock still excludes other editor processes.
            let permit_replace = open_source(target,true)?;
            check()?;
            drop(original);
            let ok = unsafe { ReplaceFileW(to.as_ptr(),from.as_ptr(),recovery.as_ptr(),0,std::ptr::null_mut(),std::ptr::null_mut()) };
            let err = if ok==0 { Some(io::Error::last_os_error()) } else { None };
            drop(permit_replace);
            if let Some(e) = err {
                if e.raw_os_error()==Some(1177) && unsafe { MoveFileExW(recovery.as_ptr(),to.as_ptr(),8) }==0 {
                    return Err(format!("无法完成替换；原文件保存在 {}，请先恢复该文件：{e}",backup.file.display()));
                }
                return Err(format!("未能原子替换源文件，请关闭 WPS/Office 或另存为：{e}"));
            }
            let _ = fs::remove_file(&backup.file);
        } else {
            check()?;
            // WRITE_THROUGH, no MOVEFILE_REPLACE_EXISTING: an intervening creator wins.
            if unsafe { MoveFileExW(from.as_ptr(),to.as_ptr(),8) }==0 {
                return Err(format!("另存为失败（不会覆盖已有文件），请选择新的文件名：{}",io::Error::last_os_error()));
            }
        }
        temp.consumed = true;
    }
    #[cfg(not(windows))] { check()?; drop(original); }
    #[cfg(not(windows))] if replace {
        fs::rename(&temp.path,target).map_err(ioerr)?; temp.consumed = true;
    } else {
        fs::hard_link(&temp.path,target).map_err(|e| format!("另存为失败（不会覆盖已有文件），请选择新的文件名：{e}"))?;
    }
    Ok(())
}
