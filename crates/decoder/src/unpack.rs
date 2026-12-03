use std::{
    error::Error,
    ffi::OsStr,
    fs::{self, File, OpenOptions},
    io::{self, Read},
    path::{Component, Path},
};

pub fn extract(input: File, directory: &Path, name: &OsStr) -> Result<(), Box<dyn Error>> {
    let (stem, format) =
        frostnova_common::archive_name::split(name).ok_or("Unsupported archive format")?;
    if format == "zip" {
        return unzip(input, directory);
    }
    let (is_tar, compression) = match format.strip_prefix("tar-") {
        Some(compression) => (true, compression),
        None => (format == "tar", format),
    };
    let mut reader: Box<dyn Read> = match compression {
        "gzip" => Box::new(flate2::read::MultiGzDecoder::new(input)),
        "bzip2" => Box::new(bzip2::read::MultiBzDecoder::new(input)),
        "xz" => Box::new(lzma_rust2::XzReader::new(input, true)),
        "zstd" => Box::new(zstd::stream::read::Decoder::new(input)?),
        "tar" => Box::new(input),
        _ => return Err("Unsupported archive compression".into()),
    };

    if is_tar {
        for entry in tar::Archive::new(&mut reader).entries()? {
            let mut entry = entry?;
            let path = safe_path(directory, &entry.path()?)?;
            let kind = entry.header().entry_type();
            if kind.is_dir() {
                fs::create_dir_all(path)?;
            } else if kind.is_file() {
                write_file(&path, &mut entry)?;
            } else {
                return Err("Archive contains a link or special file".into());
            }
        }
        // Read through the compression footer to detect a truncated stream.
        io::copy(&mut reader, &mut io::sink())?;
    } else {
        write_file(&directory.join(stem), &mut reader)?;
    }
    Ok(())
}

fn unzip(input: File, directory: &Path) -> Result<(), Box<dyn Error>> {
    let mut archive = zip::ZipArchive::new(input)?;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let name = entry.enclosed_name().ok_or("Invalid ZIP entry path")?;
        let path = safe_path(directory, &name)?;
        let mode = entry.unix_mode().unwrap_or(0) & libc::S_IFMT;
        if !matches!(mode, 0 | libc::S_IFDIR | libc::S_IFREG) {
            return Err("Archive contains a link or special file".into());
        }
        if entry.is_dir() {
            fs::create_dir_all(path)?;
        } else {
            write_file(&path, &mut entry)?;
        }
    }
    Ok(())
}

fn safe_path(directory: &Path, name: &Path) -> io::Result<std::path::PathBuf> {
    if name
        .components()
        .any(|part| !matches!(part, Component::Normal(_) | Component::CurDir))
    {
        return Err(io::Error::other("Archive entry escapes its destination"));
    }
    Ok(directory.join(name))
}

fn write_file(path: &Path, input: &mut impl Read) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut output = OpenOptions::new().write(true).create_new(true).open(path)?;
    io::copy(input, &mut output)?;
    Ok(())
}
