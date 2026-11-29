//! Atomik dosya yazımı; tray, ağ (`tokens.bin`) ve servis (`state.bin`) paylaşır.
use std::{
    io,
    path::{Path, PathBuf},
    ptr,
};
use windows_sys::Win32::Storage::FileSystem::{
    MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    REPLACEFILE_IGNORE_MERGE_ERRORS, ReplaceFileW,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Geçici dosya + `ReplaceFileW` (hedefin ACL'i korunur), hedef yoksa / olmazsa `MoveFileExW`.
pub fn write_atomic(target: &Path, data: &[u8]) -> io::Result<()> {
    let mut tmp = target.as_os_str().to_owned();
    tmp.push(".lowmon-tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, data)?;
    let (t, n) = (
        wide(&target.to_string_lossy()),
        wide(&tmp.to_string_lossy()),
    );
    // SAFETY: yollar NUL sonlu.
    let ok = unsafe {
        ReplaceFileW(
            t.as_ptr(),
            n.as_ptr(),
            ptr::null(),
            REPLACEFILE_IGNORE_MERGE_ERRORS,
            ptr::null(),
            ptr::null(),
        ) != 0
            || MoveFileExW(
                n.as_ptr(),
                t.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            ) != 0
    };
    if ok {
        Ok(())
    } else {
        let e = io::Error::last_os_error();
        let _ = std::fs::remove_file(&tmp);
        Err(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_write() {
        let p =
            std::env::temp_dir().join(format!("lowmon-test-core-atomic-{}", std::process::id()));
        write_atomic(&p, b"a").unwrap();
        write_atomic(&p, b"bb").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"bb");
        std::fs::remove_file(&p).unwrap();
    }
}
