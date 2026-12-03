//! Reading and saving files in the built-in text editor.

use crate::blocking;
use serde::Serialize;
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::Path,
    time::UNIX_EPOCH,
};

/// Larger files open in another application.
pub const MAX_TEXT: u64 = 8 * 1024 * 1024;

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TextFile {
    content: String,
    modified: Option<u64>,
    read_only: bool,
}

fn modified(metadata: &fs::Metadata) -> Option<u64> {
    metadata
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|time| time.as_millis() as u64)
}

/// Reads `path` if it is UTF-8 text without NUL bytes.
fn read(path: &Path) -> Result<Option<TextFile>, String> {
    let error = |error: std::io::Error| error.to_string();
    let file = File::open(path).map_err(error)?;
    let metadata = file.metadata().map_err(error)?;
    if !metadata.is_file() {
        return Err("This item is not a regular file".to_owned());
    }
    if metadata.len() > MAX_TEXT {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    file.take(MAX_TEXT + 1)
        .read_to_end(&mut bytes)
        .map_err(error)?;
    if bytes.len() as u64 > MAX_TEXT || bytes.contains(&0) {
        return Ok(None);
    }
    let Ok(content) = String::from_utf8(bytes) else {
        return Ok(None);
    };
    Ok(Some(TextFile {
        content,
        modified: modified(&metadata),
        read_only: rustix::fs::access(path, rustix::fs::Access::WRITE_OK).is_err(),
    }))
}

/// Replaces the file atomically and returns its new modification time.
///
/// With `expected`, the save fails with `changed` if the file was modified
/// after it was loaded.
fn write(path: &Path, content: &str, expected: Option<u64>) -> Result<Option<u64>, String> {
    let error = |error: std::io::Error| error.to_string();
    // Saving through a symbolic link updates the file it points to.
    let target = fs::canonicalize(path).map_err(error)?;
    let metadata = fs::metadata(&target).map_err(error)?;
    if !metadata.is_file() {
        return Err("This item is not a regular file".to_owned());
    }
    if expected.is_some() && modified(&metadata) != expected {
        return Err("changed".to_owned());
    }
    let directory = target.parent().ok_or("Invalid path")?;
    let mut temporary = tempfile::Builder::new()
        .prefix(".frostnova-")
        .tempfile_in(directory)
        .map_err(error)?;
    temporary.write_all(content.as_bytes()).map_err(error)?;
    let file = temporary.as_file();
    file.set_permissions(metadata.permissions())
        .map_err(error)?;
    file.sync_all().map_err(error)?;
    temporary
        .persist(&target)
        .map_err(|failure| failure.error.to_string())?;
    Ok(modified(&fs::metadata(&target).map_err(error)?))
}

/// Returns the file content, or nothing for binary and large files.
#[tauri::command]
pub async fn read_text(path: String) -> Result<Option<TextFile>, String> {
    blocking(move || read(Path::new(&path))).await
}

#[tauri::command]
pub async fn write_text(
    path: String,
    content: String,
    expected: Option<u64>,
) -> Result<Option<u64>, String> {
    if content.len() as u64 > MAX_TEXT * 4 {
        return Err("The text is too large to save".to_owned());
    }
    blocking(move || write(Path::new(&path), &content, expected)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    #[test]
    fn reads_only_text() {
        let root = tempfile::tempdir().unwrap();
        let text = root.path().join("notes.txt");
        fs::write(&text, "こんにちは\n").unwrap();
        assert_eq!(read(&text).unwrap().unwrap().content, "こんにちは\n");
        let binary = root.path().join("data.bin");
        fs::write(&binary, b"abc\0def").unwrap();
        assert!(read(&binary).unwrap().is_none());
        let latin1 = root.path().join("latin1.txt");
        fs::write(&latin1, b"caf\xe9").unwrap();
        assert!(read(&latin1).unwrap().is_none());
        assert!(read(root.path()).is_err());
    }

    #[test]
    fn saves_atomically_through_links() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("script.sh");
        fs::write(&file, "old").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o750)).unwrap();
        let link = root.path().join("link.sh");
        symlink("script.sh", &link).unwrap();
        let loaded = read(&link).unwrap().unwrap();

        let saved = write(&link, "new", loaded.modified).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "new");
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o750
        );
        assert_eq!(
            write(&file, "stale", saved.map(|time| time - 1_000)),
            Err("changed".to_owned())
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), "new");
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 2);
    }
}
