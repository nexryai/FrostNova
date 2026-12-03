use std::{io, path::Path};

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

    let staging = tempfile::Builder::new()
        .prefix(".sway-finder-")
        .tempdir_in(directory)?;
    let output = crate::decode::child(path, "archive")?
        .arg(staging.path())
        .arg(name)
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(
            String::from_utf8_lossy(&output.stderr).trim(),
        ));
    }

    rustix::fs::renameat_with(
        rustix::fs::CWD,
        staging.path(),
        rustix::fs::CWD,
        &destination,
        rustix::fs::RenameFlags::NOREPLACE,
    )?;
    Ok(())
}
