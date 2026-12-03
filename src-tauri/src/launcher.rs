//! Opens files in other applications outside the network restrictions.
//!
//! Processes inherit Landlock restrictions, so an application started by
//! FrostNova would have no network access. A helper forked before the
//! restrictions apply runs `xdg-open` instead. It accepts only absolute
//! paths of regular files, so it cannot be used to open URLs.

use std::{
    ffi::OsString,
    fs::File,
    io::{self, BufRead, BufReader, Write},
    os::{
        fd::{FromRawFd, OwnedFd},
        unix::ffi::{OsStrExt, OsStringExt},
    },
    path::Path,
    process::{Command, Stdio},
    sync::Mutex,
};

pub struct Launcher(Mutex<File>);

impl Launcher {
    /// Forks the helper. Call this before any other thread starts.
    pub fn spawn() -> io::Result<Self> {
        let mut fds = [0; 2];
        if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
            return Err(io::Error::last_os_error());
        }
        let (read, write) = unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) };
        match unsafe { libc::fork() } {
            -1 => Err(io::Error::last_os_error()),
            0 => {
                drop(write);
                serve(File::from(read));
                unsafe { libc::_exit(0) }
            }
            _ => Ok(Self(Mutex::new(File::from(write)))),
        }
    }

    pub fn open(&self, path: &Path) -> io::Result<()> {
        let mut request = path.as_os_str().as_bytes().to_vec();
        if request.contains(&0) {
            return Err(io::Error::other("Invalid path"));
        }
        request.push(0);
        self.0.lock().unwrap().write_all(&request)
    }
}

fn serve(input: File) {
    // Let the kernel reap the opened applications.
    unsafe { libc::signal(libc::SIGCHLD, libc::SIG_IGN) };
    let mut input = BufReader::new(input);
    let mut request = Vec::new();
    // The pipe closes when FrostNova exits.
    while input.read_until(0, &mut request).is_ok_and(|read| read > 0) {
        request.pop_if(|byte| *byte == 0);
        let path = OsString::from_vec(std::mem::take(&mut request));
        let path = Path::new(&path);
        if path.is_absolute() && path.is_file() {
            let _ = Command::new("xdg-open")
                .arg(path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
        }
    }
}
