use std::{fs::File, io, path::Path};

/// Extracts `path` into a new folder in `directory`.
///
/// Entries are written to a hidden staging folder, which is renamed into
/// place only after the whole archive has been read.
pub fn extract(path: &Path, directory: &Path) -> io::Result<()> {
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::other("Missing filename"))?;
    let (stem, _) = crate::archive_name::split(name)
        .ok_or_else(|| io::Error::other("Unsupported archive format"))?;
    let destination = directory.join(stem);
    if destination.symlink_metadata().is_ok() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("{} already exists", stem.to_string_lossy()),
        ));
    }

    let input = File::open(path)?;
    if !input.metadata()?.is_file() {
        return Err(io::Error::other("Choose a regular file"));
    }
    let staging = tempfile::Builder::new()
        .prefix(".frostnova-")
        .tempdir_in(directory)?;
    crate::unpack::extract(input, staging.path(), name)
        .map_err(|error| io::Error::other(error.to_string()))?;

    rustix::fs::renameat_with(
        rustix::fs::CWD,
        staging.path(),
        rustix::fs::CWD,
        &destination,
        rustix::fs::RenameFlags::NOREPLACE,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn extracts_into_a_new_folder() {
        let root = tempfile::tempdir().unwrap();
        let archive = root.path().join("bundle.tar");
        let mut builder = tar::Builder::new(File::create(&archive).unwrap());
        let mut header = tar::Header::new_gnu();
        header.set_size(5);
        header.set_mode(0o644);
        header.set_cksum();
        builder
            .append_data(&mut header, "inner/hello.txt", &b"hello"[..])
            .unwrap();
        builder.finish().unwrap();
        drop(builder);

        extract(&archive, root.path()).unwrap();
        assert_eq!(
            fs::read(root.path().join("bundle/inner/hello.txt")).unwrap(),
            b"hello"
        );
        assert!(extract(&archive, root.path()).is_err());
    }

    #[test]
    fn rejects_entries_that_escape() {
        let root = tempfile::tempdir().unwrap();
        let archive = root.path().join("evil.zip");
        let mut writer = zip::ZipWriter::new(File::create(&archive).unwrap());
        writer
            .start_file("../escape.txt", zip::write::SimpleFileOptions::default())
            .unwrap();
        io::Write::write_all(&mut writer, b"x").unwrap();
        writer.finish().unwrap();

        assert!(extract(&archive, root.path()).is_err());
        assert!(!root.path().join("escape.txt").exists());
        assert!(!root.path().join("evil").exists());
    }
}
