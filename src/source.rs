//! Guarded source replacement shared by Reaper and the formatter.
use std::{
    fs,
    io::{self, Write},
    path::Path,
};

pub fn replace_if_unchanged(path: &Path, source: &str, candidate: &str) -> io::Result<()> {
    let meta = path.symlink_metadata()?;
    if !meta.is_file() || meta.permissions().readonly() {
        return Err(io::Error::other(
            "Source edits require a writable regular file. Symlinks are unsupported.",
        ));
    }
    #[cfg(unix)]
    let single_link = std::os::unix::fs::MetadataExt::nlink(&meta) == 1;
    #[cfg(windows)]
    let single_link = {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
        };
        let file = fs::File::open(path)?;
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: file owns the live handle for the duration of the call.
        // info is a valid writable structure and its pointer is not retained.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        info.nNumberOfLinks == 1
    };
    #[cfg(any(unix, windows))]
    if !single_link {
        return Err(io::Error::other(
            "Cannot replace a file with multiple hard links.",
        ));
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    staged.write_all(candidate.as_bytes())?;
    staged.as_file().set_permissions(meta.permissions())?;
    staged.as_file().sync_all()?;
    if !path.symlink_metadata()?.is_file() || fs::read(path)? != source.as_bytes() {
        return Err(io::Error::other(
            "The source changed during verification. Review it and retry.",
        ));
    }
    staged.persist(path).map_err(|e| e.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_stale_source() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("user.scy");
        fs::write(&file, "independent edit").unwrap();
        assert!(replace_if_unchanged(&file, "original", "new").is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "independent edit");
    }
}
