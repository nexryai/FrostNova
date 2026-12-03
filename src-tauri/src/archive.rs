//! Archive extraction in a restricted child process.
//!
//! FrostNova runs its own executable again in extraction mode, so it still
//! ships as a single file. The child receives the archive as a read-only
//! standard input and can write only inside a staging folder, which the
//! parent renames into place after the child succeeds.

use std::{
    ffi::OsString,
    fs::{File, OpenOptions},
    io,
    os::{fd::FromRawFd, unix::fs::OpenOptionsExt, unix::process::ExitStatusExt},
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
};

/// The first argument that starts FrostNova in extraction mode.
pub const EXTRACT_MODE: &str = "--frostnova-extract-archive";

/// Extracts `path` into a new folder in `directory`.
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

    let input = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)?;
    if !input.metadata()?.is_file() {
        return Err(io::Error::other("Choose a regular file"));
    }
    let staging = tempfile::Builder::new()
        .prefix(".frostnova-")
        .tempdir_in(directory)?;
    // /proc/self/exe keeps working when the executable is replaced on disk.
    let output = Command::new("/proc/self/exe")
        .arg(EXTRACT_MODE)
        .arg(staging.path())
        .arg(name)
        .env_clear()
        .stdin(input)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(io::Error::other(match output.status.signal() {
            Some(_) if message.contains("memory allocation") => {
                "The archive needs more memory than extraction allows".to_owned()
            }
            Some(signal) if message.is_empty() => {
                format!("Extraction stopped with signal {signal}")
            }
            _ => message,
        }));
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

/// Runs extraction mode. The arguments are the staging folder and the
/// archive filename, and standard input is the archive.
pub fn run_child(mut arguments: impl Iterator<Item = OsString>) -> ExitCode {
    // Keep only standard input, output and error.
    if unsafe { libc::syscall(libc::SYS_close_range, 3u32, u32::MAX, 0u32) } != 0 {
        eprintln!("{}", io::Error::last_os_error());
        return ExitCode::FAILURE;
    }
    let (Some(output), Some(name)) = (arguments.next().map(PathBuf::from), arguments.next()) else {
        eprintln!("Missing extraction arguments");
        return ExitCode::FAILURE;
    };
    if let Err(error) = crate::sandbox::restrict_extraction(&output) {
        eprintln!("Extraction requires Landlock ABI 4: {error}");
        return ExitCode::FAILURE;
    }
    let input = unsafe { File::from_raw_fd(0) };
    match crate::unpack::extract(input, &output, &name) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
