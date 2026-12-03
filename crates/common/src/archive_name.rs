use std::{ffi::OsStr, os::unix::ffi::OsStrExt};

pub fn split(name: &OsStr) -> Option<(&OsStr, &str)> {
    let bytes = name.as_bytes();
    let lowercase = bytes.to_ascii_lowercase();
    for (suffix, format) in [
        (".tar.gz", "tar-gzip"),
        (".tar.bz2", "tar-bzip2"),
        (".tar.xz", "tar-xz"),
        (".tar.zst", "tar-zstd"),
        (".tgz", "tar-gzip"),
        (".tbz2", "tar-bzip2"),
        (".tbz", "tar-bzip2"),
        (".txz", "tar-xz"),
        (".tzst", "tar-zstd"),
        (".tar", "tar"),
        (".zip", "zip"),
        (".gz", "gzip"),
        (".bz2", "bzip2"),
        (".xz", "xz"),
        (".zst", "zstd"),
    ] {
        if let Some(stem) = lowercase.strip_suffix(suffix.as_bytes())
            && !matches!(stem, b"" | b"." | b"..")
        {
            return Some((OsStr::from_bytes(&bytes[..stem.len()]), format));
        }
    }
    None
}
