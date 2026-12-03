use crate::{blocking, files};
use std::{fs::OpenOptions, io::Read, os::unix::fs::OpenOptionsExt, path::Path};

const MAX_PDF: u64 = 64 * 1024 * 1024;

fn read(path: &Path) -> Result<Vec<u8>, String> {
    if !path.is_absolute() || files::kind(path) != Some(files::Kind::Pdf) {
        return Err("Select a local PDF file".to_owned());
    }
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .map_err(|error| error.to_string())?;
    let metadata = file.metadata().map_err(|error| error.to_string())?;
    if !metadata.is_file() {
        return Err("This item is not a regular file".to_owned());
    }
    let size_error = "The built-in viewer supports PDFs up to 64 MiB";
    if metadata.len() > MAX_PDF {
        return Err(size_error.to_owned());
    }
    let mut bytes = Vec::new();
    file.take(MAX_PDF + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MAX_PDF {
        return Err(size_error.to_owned());
    }
    if !bytes.starts_with(b"%PDF-") {
        return Err("This file does not have a PDF header".to_owned());
    }
    Ok(bytes)
}

#[tauri::command]
pub async fn read_pdf(path: String) -> Result<tauri::ipc::Response, String> {
    blocking(move || read(Path::new(&path)).map(tauri::ipc::Response::new)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_bounded_pdf_files() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("document.PDF");
        let mut file = std::fs::File::create(&path).unwrap();
        assert!(read(&path).is_err());
        std::io::Write::write_all(&mut file, b"%PDF-1.7\n").unwrap();
        assert_eq!(read(&path).unwrap(), b"%PDF-1.7\n");
        file.set_len(MAX_PDF + 1).unwrap();
        assert!(read(&path).is_err());
        let folder = directory.path().join("folder.pdf");
        std::fs::create_dir(&folder).unwrap();
        assert!(read(&folder).is_err());
    }
}
