//! Publication boundary for the full editor. Neither a successful import nor a temporary
//! export is permission to replace a changed file. Generated packages are inspected as data.
use super::{ioerr, transaction, Res};
use std::{fs::File, io::{self, Read, Seek, SeekFrom}, path::Path};

pub(crate) const STALE: &str = "源文件已更改，请另存为副本或重新打开文件";

#[cfg(windows)]
fn sha256(mut f: &File) -> Res<String> {
    use std::{ffi::c_void, ptr::null_mut};
    type H = *mut c_void;
    #[link(name="bcrypt")]
    extern "system" {
        fn BCryptOpenAlgorithmProvider(out: *mut H, alg: *const u16, provider: *const u16, flags: u32) -> i32;
        fn BCryptCloseAlgorithmProvider(h: H, flags: u32) -> i32;
        fn BCryptCreateHash(h: H, hash: *mut H, obj: *mut u8, len: u32, secret: *mut u8, n: u32, flags: u32) -> i32;
        fn BCryptDestroyHash(h: H) -> i32;
        fn BCryptHashData(h: H, data: *const u8, len: u32, flags: u32) -> i32;
        fn BCryptFinishHash(h: H, data: *mut u8, len: u32, flags: u32) -> i32;
    }
    let check = |status: i32| if status < 0 { Err(format!("无法计算文件摘要：{status:X}")) } else { Ok(()) };
    struct Provider(H); impl Drop for Provider {fn drop(&mut self) {unsafe {BCryptCloseAlgorithmProvider(self.0,0);}}}
    struct Hash(H); impl Drop for Hash {fn drop(&mut self) {unsafe {BCryptDestroyHash(self.0);}}}
    let mut h = null_mut();
    unsafe { check(BCryptOpenAlgorithmProvider(&mut h, [83,72,65,50,53,54,0].as_ptr(),std::ptr::null(),0))?; }
    let alg = Provider(h);
    unsafe { check(BCryptCreateHash(alg.0,&mut h,null_mut(),0,null_mut(),0,0))?; }
    let hash = Hash(h);
    f.seek(SeekFrom::Start(0)).map_err(ioerr)?;
    let mut buf = [0;65536];
    loop { let n=f.read(&mut buf).map_err(ioerr)?; if n==0 {break;} unsafe {check(BCryptHashData(hash.0,buf.as_ptr(),n as u32,0))?;} }
    let mut digest=[0;32]; unsafe {check(BCryptFinishHash(hash.0,digest.as_mut_ptr(),32,0))?;}
    Ok(digest.iter().map(|v|format!("{v:02x}")).collect())
}

#[cfg(not(windows))]
fn sha256(_: &File) -> Res<String> { Err("仅支持 Windows 文件替换".into()) }

pub(crate) fn replace(path: &Path, generated: &Path, expected: &str) -> Res<()> {
    let ext = ["docx","xlsx"].into_iter().find(|e|path.extension().is_some_and(|s|s.eq_ignore_ascii_case(e))).ok_or("仅可覆盖普通 .docx/.xlsx 文件")?;
    if expected.len()!=64 || !expected.bytes().all(|v|v.is_ascii_hexdigit()) {return Err("文件摘要无效".into());}
    let _lock=transaction::lock(path,ext)?;
    let original=transaction::source(path,ext)?;
    if original.metadata().map_err(ioerr)?.permissions().readonly() {return Err("源文件为只读，请另存为".into());}
    if !expected.eq_ignore_ascii_case(&sha256(&original)?) {return Err(STALE.into());}
    let mut exported=transaction::source(generated,ext)?;
    for p in [path,generated] {
        if ext=="docx" { let s=super::word::preview_body(p)?; super::word::editable_body(&s)?; }
        else { super::eligible(p)?; }
    }
    let (temp,mut f)=transaction::temp(path)?;
    io::copy(&mut exported,&mut f).map_err(ioerr)?;
    transaction::permissions(&original,&f)?; f.sync_all().map_err(ioerr)?; drop(f);
    // original denies both modification and rename throughout validation/copy and until
    // publish overlaps the replacement handle. No unlocked second fingerprint window.
    transaction::publish(temp,path,true,original,||Ok(()))
}
