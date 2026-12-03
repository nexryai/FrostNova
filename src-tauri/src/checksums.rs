use crate::blocking;
use md5::Md5;
use serde::Serialize;
use sha2::{Digest, Sha256, Sha512};
use std::{
    fmt::Write as _,
    fs::{self, OpenOptions},
    io::{self, Read},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};

#[derive(Serialize)]
pub struct Checksums {
    md5: String,
    sha256: String,
    sha512: String,
}

fn hex(bytes: &[u8]) -> String {
    let mut result = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(result, "{byte:02x}").expect("writing to a string cannot fail");
    }
    result
}

fn file_version(info: &fs::Metadata) -> (u64, u64, u64, i64, i64) {
    (
        info.dev(),
        info.ino(),
        info.len(),
        info.ctime(),
        info.ctime_nsec(),
    )
}

fn checksums(path: &Path) -> io::Result<Checksums> {
    if !path.is_absolute() {
        return Err(io::Error::other("Expected an absolute file path"));
    }
    if !fs::metadata(path)?.is_file() {
        return Err(io::Error::other("Checksums require a regular file"));
    }
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)?;
    let before = file.metadata()?;
    if !before.is_file() {
        return Err(io::Error::other("Checksums require a regular file"));
    }
    let (mut md5, mut sha256, mut sha512) = (Md5::new(), Sha256::new(), Sha512::new());
    let mut buffer = [0; 64 * 1024];
    // Limit the read to the initial length; a concurrently growing file must not keep us reading.
    let mut input = (&mut file).take(before.len().saturating_add(1));
    loop {
        let length = match input.read(&mut buffer) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            result => result?,
        };
        if length == 0 {
            break;
        }
        let bytes = &buffer[..length];
        md5.update(bytes);
        sha256.update(bytes);
        sha512.update(bytes);
    }
    if input.limit() != 1 || file_version(&before) != file_version(&fs::metadata(path)?) {
        return Err(io::Error::other(
            "The file changed while calculating checksums",
        ));
    }
    Ok(Checksums {
        md5: hex(&md5.finalize()),
        sha256: hex(&sha256.finalize()),
        sha512: hex(&sha512.finalize()),
    })
}

#[tauri::command]
pub async fn file_checksums(path: String) -> Result<Checksums, String> {
    blocking(move || checksums(Path::new(&path)).map_err(|error| error.to_string())).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_file_bytes_with_all_three_algorithms() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("example");
        fs::write(&path, b"abc").unwrap();
        let result = checksums(&path).unwrap();
        assert_eq!(result.md5, "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(
            result.sha256,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            result.sha512,
            "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"
        );
        assert!(checksums(directory.path()).is_err());
    }
}
