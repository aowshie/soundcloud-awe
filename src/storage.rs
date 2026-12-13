//! Local account data. Session tokens never go through the settings serializer.
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

pub fn path(name: &str) -> io::Result<PathBuf> {
    #[cfg(windows)]
    let root = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(target_os = "macos")]
    let root = std::env::var_os("HOME").map(|p| PathBuf::from(p).join("Library/Caches"));
    let root = root
        .filter(|p| p.is_absolute())
        .ok_or_else(|| io::Error::other("Missing user directory"))?;
    Ok(root.join("dev.scawe.desktop").join(name))
}

pub fn remove(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

pub fn read(path: &Path, limit: u64) -> io::Result<Option<Vec<u8>>> {
    let file = match std::fs::File::open(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        result => result?,
    };
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.is_empty() || bytes.len() as u64 > limit {
        return Err(io::ErrorKind::InvalidData.into());
    }
    #[cfg(windows)]
    let bytes = dpapi(&bytes, false)?;
    Ok(Some(bytes))
}

// Stage in the destination directory. Only the owner of the current session
// should commit a background cache write.
pub fn stage(path: &Path, bytes: &[u8]) -> io::Result<tempfile::NamedTempFile> {
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    std::fs::create_dir_all(dir)?;
    #[cfg(windows)]
    let encrypted = dpapi(bytes, true)?;
    #[cfg(windows)]
    let bytes = encrypted.as_slice();
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    Ok(tmp)
}

#[cfg(windows)]
fn dpapi(input: &[u8], encrypt: bool) -> io::Result<Vec<u8>> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };
    let data = CRYPT_INTEGER_BLOB {
        cbData: input
            .len()
            .try_into()
            .map_err(|_| io::ErrorKind::InvalidInput)?,
        pbData: input.as_ptr().cast_mut(),
    };
    let mut out = CRYPT_INTEGER_BLOB::default();
    // DPAPI borrows the input for this call and allocates the output with LocalAlloc.
    // No machine-wide scope or interactive prompts.
    unsafe {
        if encrypt {
            CryptProtectData(
                &data,
                windows::core::PCWSTR::null(),
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &data,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        }
        .map_err(io::Error::other)?;
        if out.pbData.is_null() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let bytes = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let result = bytes.to_vec();
        if !encrypt {
            for byte in bytes {
                std::ptr::write_volatile(byte, 0);
            }
        }
        let _ = LocalFree(Some(HLOCAL(out.pbData.cast())));
        Ok(result)
    }
}
