//! Opens files in other applications outside the network restrictions.
//!
//! Processes inherit Landlock and seccomp restrictions, so an application
//! started by FrostNova would have no network access. A helper forked before
//! the restrictions apply starts applications instead. It accepts only
//! absolute paths, desktop entry IDs it resolves itself, directories to open
//! a terminal in, and requests to elevate the fixed storage helper for a
//! filesystem UUID.

use std::{
    ffi::{OsStr, OsString},
    io::{self, BufRead, BufReader, Write},
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::MetadataExt,
        net::UnixStream,
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex},
};

#[derive(Clone)]
pub struct Launcher(Arc<Mutex<BufReader<UnixStream>>>);

impl Launcher {
    /// Forks the helper. Call this before any other thread starts.
    pub fn spawn() -> io::Result<(Self, crate::polkit::Ui)> {
        let (caller, helper) = UnixStream::pair()?;
        let (auth_ui, agent) = crate::polkit::channel()?;
        match unsafe { libc::fork() } {
            -1 => Err(io::Error::last_os_error()),
            0 => {
                drop(caller);
                drop(auth_ui);
                serve(helper, agent);
                unsafe { libc::_exit(0) }
            }
            _ => Ok((Self(Arc::new(Mutex::new(BufReader::new(caller)))), auth_ui)),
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

    /// Opens a terminal emulator in the directory `path`.
    pub fn open_terminal(&self, path: &Path) -> io::Result<()> {
        self.send(&[b"terminal", path.as_os_str().as_bytes()])
    }

    fn send(&self, fields: &[&[u8]]) -> io::Result<()> {
        let mut socket = self
            .0
            .try_lock()
            .map_err(|_| io::Error::other("The storage helper is busy"))?;
        Self::send_to(socket.get_mut(), fields)
    }

    fn send_to(output: &mut UnixStream, fields: &[&[u8]]) -> io::Result<()> {
        let mut request = Vec::new();
        for field in fields {
            if field.contains(&0) {
                return Err(io::Error::other("Invalid request"));
            }
            request.extend_from_slice(field);
            request.push(0);
        }
        output.write_all(&request)
    }

    pub fn storage(&self, uuid: &str, unmount: bool) -> Result<(), String> {
        let action: &[u8] = if unmount { b"unmount" } else { b"mount" };
        self.request(&[b"storage", action, uuid.as_bytes()])
    }

    pub fn network(&self, action: &str, protocol: &str, source: &str) -> Result<(), String> {
        self.request(&[
            b"network",
            action.as_bytes(),
            protocol.as_bytes(),
            source.as_bytes(),
        ])
    }

    pub fn smb(&self, source: &str, account: &str, password: &str) -> Result<(), String> {
        self.request(&[
            b"smb",
            source.as_bytes(),
            account.as_bytes(),
            password.as_bytes(),
        ])
    }

    fn request(&self, fields: &[&[u8]]) -> Result<(), String> {
        let mut socket = self
            .0
            .try_lock()
            .map_err(|_| "Another storage operation is in progress")?;
        Self::send_to(socket.get_mut(), fields).map_err(|error| error.to_string())?;
        let mut reply = String::new();
        if socket
            .read_line(&mut reply)
            .map_err(|error| error.to_string())?
            == 0
        {
            return Err("Storage helper disconnected".to_owned());
        }
        serde_json::from_str(&reply).map_err(|error| error.to_string())?
    }
}

fn field(input: &mut impl BufRead) -> Option<Vec<u8>> {
    let mut value = Vec::new();
    input.read_until(0, &mut value).ok()?;
    (value.pop() == Some(0)).then_some(value)
}

fn serve(input: UnixStream, mut agent: crate::polkit::Agent) {
    let mut input = BufReader::new(input);
    while let Some(kind) = field(&mut input) {
        match kind.as_slice() {
            b"open" => {
                let Some(path) = field(&mut input) else { break };
                let path = PathBuf::from(OsString::from_vec(path));
                if path.is_absolute() && path.is_file() {
                    launch(&[OsStr::new("xdg-open"), path.as_os_str()]);
                }
            }
            b"with" => {
                let (Some(id), Some(path)) = (field(&mut input), field(&mut input)) else {
                    break;
                };
                if let (Ok(id), Ok(path)) = (String::from_utf8(id), String::from_utf8(path)) {
                    open_with(&id, &path);
                }
            }
            b"terminal" => {
                let Some(path) = field(&mut input) else { break };
                let path = PathBuf::from(OsString::from_vec(path));
                if path.is_absolute()
                    && path.is_dir()
                    && let Some(command) = crate::apps::terminal_in(&path)
                {
                    launch_in(&command, Some(&path));
                }
            }
            b"storage" => {
                let (Some(action), Some(uuid)) = (field(&mut input), field(&mut input)) else {
                    break;
                };
                if reply(
                    input.get_mut(),
                    elevate(&mut agent, crate::storage::MODE, &[&action, &uuid], None),
                )
                .is_err()
                {
                    break;
                }
            }
            b"network" => {
                let (Some(action), Some(protocol), Some(source)) =
                    (field(&mut input), field(&mut input), field(&mut input))
                else {
                    break;
                };
                if reply(
                    input.get_mut(),
                    elevate(
                        &mut agent,
                        crate::network_drives::MODE,
                        &[&action, &protocol, &source],
                        None,
                    ),
                )
                .is_err()
                {
                    break;
                }
            }
            b"smb" => {
                let (Some(source), Some(account), Some(password)) =
                    (field(&mut input), field(&mut input), field(&mut input))
                else {
                    break;
                };
                let result = elevate(
                    &mut agent,
                    crate::network_drives::MODE,
                    &[b"mount", b"cifs", &source, &account],
                    Some(&password),
                );
                if reply(input.get_mut(), result).is_err() {
                    break;
                }
            }
            _ => break,
        }
    }
}

fn reply(socket: &mut UnixStream, result: Result<(), String>) -> io::Result<()> {
    writeln!(socket, "{}", serde_json::to_string(&result)?)
}

fn elevate(
    agent: &mut crate::polkit::Agent,
    mode: &str,
    arguments: &[&[u8]],
    password: Option<&[u8]>,
) -> Result<(), String> {
    let executable = std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .map_err(|error| error.to_string())?;
    for path in executable.ancestors() {
        let metadata = std::fs::metadata(path).map_err(|error| error.to_string())?;
        if metadata.uid() != 0 || metadata.mode() & 0o022 != 0 {
            return Err("Install frostnova in a root-owned location, such as /usr/local/bin, to enable mounting".to_owned());
        }
    }
    let stdin = if let Some(password) = password {
        crate::network_drives::password_input(password)?
    } else {
        Stdio::null()
    };
    let operation = match (mode, arguments.first().copied()) {
        (crate::storage::MODE, Some(b"unmount")) => "Unmount a storage volume",
        (crate::storage::MODE, _) => "Mount a storage volume",
        (_, Some(b"unmount")) => "Unmount a network drive",
        _ => "Mount a network drive",
    };
    let mut command = Command::new("/usr/bin/pkexec");
    command
        .arg("--disable-internal-agent")
        .arg(&executable)
        .arg(mode)
        .args(arguments.iter().map(|value| OsStr::from_bytes(value)))
        .stdin(stdin);
    let result = agent.run(command, operation)?;
    if result.status.success() {
        return Ok(());
    }
    if result.status.code() == Some(126) {
        return Err("Authentication failed or was cancelled".to_owned());
    }
    let message = String::from_utf8_lossy(&result.stderr);
    if message.contains("No authentication agent found") {
        return Err("Polkit did not reach FrostNova’s authentication agent".to_owned());
    }
    if message.trim().is_empty() {
        return Err("Storage operation failed".to_owned());
    }
    Err(message.trim().to_owned())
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
    launch_in(command, None);
}

fn launch_in(command: &[impl AsRef<OsStr>], directory: Option<&Path>) {
    let mut builder = Command::new(&command[0]);
    if let Some(directory) = directory {
        builder.current_dir(directory);
    }
    let Ok(mut child) = builder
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
