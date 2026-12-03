use std::{
    fs::OpenOptions,
    io::{self, Read},
    os::unix::fs::OpenOptionsExt,
    path::Path,
    process::{Command, Stdio},
    thread::JoinHandle,
};

/// Prepares a decoder process that receives `path` as a read-only stdin.
///
/// The decoder starts with an empty environment, closes every other
/// descriptor and enforces Landlock and seccomp before it reads the input.
pub fn child(path: &Path, mode: &str) -> io::Result<Command> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("Choose a regular file"));
    }
    let mut command = Command::new(std::env::current_exe()?.with_file_name("frostnova-decoder"));
    command
        .arg(mode)
        .env_clear()
        .stdin(file)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    Ok(command)
}

/// Keeps the start of the decoder's error output and drains the rest.
pub fn error_reader(mut stderr: impl Read + Send + 'static, keep: u64) -> JoinHandle<String> {
    std::thread::spawn(move || {
        let mut kept = Vec::new();
        let _ = (&mut stderr).take(keep).read_to_end(&mut kept);
        let _ = io::copy(&mut stderr, &mut io::sink());
        String::from_utf8_lossy(&kept).trim().to_owned()
    })
}
