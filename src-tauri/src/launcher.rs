//! Opens files in other applications outside the network restrictions.
//!
//! Processes inherit Landlock and seccomp restrictions, so an application
//! started by FrostNova would have no network access. A helper forked before
//! the restrictions apply starts applications instead. It accepts only
//! absolute paths of existing files and desktop entry IDs, which it resolves
//! itself, so it cannot be asked to run arbitrary commands or open URLs.

use std::{
    ffi::{OsStr, OsString},
    fs::File,
    io::{self, BufRead, BufReader, Write},
    os::{
        fd::{FromRawFd, OwnedFd},
        unix::{
            ffi::{OsStrExt, OsStringExt},
            process::CommandExt,
        },
    },
    path::{Path, PathBuf},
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

    /// Opens a file in its default application.
    pub fn open(&self, path: &Path) -> io::Result<()> {
        self.send(&[b"open", path.as_os_str().as_bytes()])
    }

    /// Opens a file or folder with the desktop entry `id`.
    pub fn open_with(&self, id: &str, path: &Path) -> io::Result<()> {
        self.send(&[b"with", id.as_bytes(), path.as_os_str().as_bytes()])
    }

    fn send(&self, fields: &[&[u8]]) -> io::Result<()> {
        let mut request = Vec::new();
        for field in fields {
            if field.contains(&0) {
                return Err(io::Error::other("Invalid request"));
            }
            request.extend_from_slice(field);
            request.push(0);
        }
        self.0.lock().unwrap().write_all(&request)
    }
}

fn serve(input: File) {
    let mut input = BufReader::new(input);
    // Each field ends with a NUL byte. The pipe closes when FrostNova exits.
    let mut field = || {
        let mut value = Vec::new();
        match input.read_until(0, &mut value) {
            Ok(_) if value.pop() == Some(0) => Some(value),
            _ => None,
        }
    };
    while let Some(kind) = field() {
        match kind.as_slice() {
            b"open" => {
                let Some(path) = field() else { break };
                let path = PathBuf::from(OsString::from_vec(path));
                if path.is_absolute() && path.is_file() {
                    launch(&[OsStr::new("xdg-open"), path.as_os_str()]);
                }
            }
            b"with" => {
                let (Some(id), Some(path)) = (field(), field()) else {
                    break;
                };
                if let (Ok(id), Ok(path)) = (String::from_utf8(id), String::from_utf8(path)) {
                    open_with(&id, &path);
                }
            }
            _ => break,
        }
    }
}

fn open_with(id: &str, path: &str) {
    let target = Path::new(path);
    if !crate::apps::valid_id(id) || !target.is_absolute() || target.symlink_metadata().is_err() {
        return;
    }
    if let Some(entry) = crate::apps::find(id)
        && let Ok(command) = crate::apps::command(&entry, path)
    {
        launch(&command);
    }
}

fn launch(command: &[impl AsRef<OsStr>]) {
    let Ok(mut child) = Command::new(&command[0])
        .args(&command[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // Keep terminal signals sent to FrostNova away from the application.
        .process_group(0)
        .spawn()
    else {
        return;
    };
    // Reap the application when it exits. Ignoring SIGCHLD instead would be
    // inherited by the application and break its own child processes.
    std::thread::spawn(move || child.wait());
}
