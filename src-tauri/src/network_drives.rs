use crate::{blocking, launcher::Launcher, storage::root_directory};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fmt::Write as _,
    fs::{self, File},
    io::{self, Read, Write},
    os::fd::OwnedFd,
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
};

pub const MODE: &str = "--frostnova-network-drive";
const ROOT: &str = "/var/frostnova/network";

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Drive {
    name: String,
    protocol: String,
    source: String,
    #[serde(default)]
    username: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    drive: Drive,
    mountpoint: PathBuf,
    mounted: bool,
}

fn source_valid(protocol: &str, source: &str) -> bool {
    let parts = match protocol {
        "nfs" => source.rsplit_once(":/"),
        "cifs" => source
            .strip_prefix("//")
            .and_then(|rest| rest.split_once('/')),
        _ => None,
    };
    let Some((host, share)) = parts else {
        return false;
    };
    let host_valid = !host.is_empty()
        && !host.starts_with('-')
        && host
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'));
    let ipv6_valid = host
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'))
        .is_some_and(|address| address.parse::<std::net::Ipv6Addr>().is_ok());
    source.len() <= 512
        && (host_valid || (protocol == "nfs" && ipv6_valid))
        && (!share.is_empty() || protocol == "nfs")
        && share.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'.' | b'_' | b'-' | b'$')
        })
        && !share.split('/').any(|part| matches!(part, "." | ".."))
        && (protocol != "cifs" || !share.contains('/'))
}

fn target(uid: u32, protocol: &str, source: &str) -> PathBuf {
    let hash = Sha256::digest(format!("{protocol}:{source}"));
    let mut id = String::with_capacity(hash.len() * 2);
    for byte in hash {
        write!(id, "{byte:02x}").expect("writing to a string cannot fail");
    }
    Path::new(ROOT).join(uid.to_string()).join(id)
}

// Accept ACCOUNT and DOMAIN\ACCOUNT. Never let an account supply mount options.
fn account_valid(name: &str) -> bool {
    let mut parts = name.split('\\');
    let valid = |part: &str| {
        !part.is_empty()
            && part.len() <= 128
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-@$ ".contains(&b))
    };
    parts.next().is_some_and(valid) && parts.next().is_none_or(valid) && parts.next().is_none()
}

fn password_valid(password: &[u8]) -> bool {
    !password.is_empty()
        && password.len() <= 255
        && !password.iter().any(|b| matches!(b, 0 | b'\n' | b'\r'))
}

pub fn password_input(password: &[u8]) -> Result<Stdio, String> {
    if !password_valid(password) {
        return Err("Invalid SMB password".to_owned());
    }
    let (mut writer, reader) = UnixStream::pair().map_err(|error| error.to_string())?;
    writer
        .write_all(password)
        .map_err(|error| error.to_string())?;
    Ok(Stdio::from(OwnedFd::from(reader)))
}

fn mount_types(target: &Path) -> Result<Vec<String>, String> {
    let info = fs::read_to_string("/proc/self/mountinfo").map_err(|error| error.to_string())?;
    Ok(info
        .lines()
        .filter_map(|line| {
            let (fields, details) = line.split_once(" - ")?;
            if fields.split_ascii_whitespace().nth(4) != target.to_str() {
                return None;
            }
            details.split_ascii_whitespace().next().map(str::to_owned)
        })
        .collect())
}

fn expected_mount(types: &[String], protocol: &str) -> bool {
    matches!(types, [kind] if kind == protocol || (protocol == "nfs" && kind == "nfs4"))
}

fn uid() -> u32 {
    unsafe { libc::getuid() }
}

fn config() -> Result<PathBuf, String> {
    dirs::config_dir()
        .map(|dir| dir.join("frostnova/network-drives.json"))
        .ok_or_else(|| "The configuration directory is unavailable".to_owned())
}

fn read_drives(path: &Path) -> Result<Vec<Drive>, String> {
    match fs::read(path) {
        Ok(data) => serde_json::from_slice(&data).map_err(|error| error.to_string()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error.to_string()),
    }
}

fn status(drive: Drive) -> Result<Status, String> {
    let mountpoint = target(uid(), &drive.protocol, &drive.source);
    let mounted = expected_mount(&mount_types(&mountpoint)?, &drive.protocol);
    Ok(Status {
        drive,
        mountpoint,
        mounted,
    })
}

#[tauri::command]
pub async fn network_drives() -> Result<Vec<Status>, String> {
    blocking(|| read_drives(&config()?)?.into_iter().map(status).collect()).await
}

#[tauri::command]
pub async fn add_network_drive(drive: Drive) -> Result<Status, String> {
    blocking(move || {
        let drive = Drive {
            name: drive.name.trim().to_owned(),
            source: drive.source.trim().to_owned(),
            protocol: drive.protocol,
            username: drive.username.trim().to_owned(),
        };
        if drive.name.is_empty()
            || drive.name.len() > 200
            || !source_valid(&drive.protocol, &drive.source)
        {
            return Err("Enter a name and a valid network share address.".to_owned());
        }
        if !drive.username.is_empty()
            && (drive.protocol != "cifs" || !account_valid(&drive.username))
        {
            return Err("Enter an SMB account as username or DOMAIN\\username.".to_owned());
        }
        let path = config()?;
        let directory = path.parent().ok_or("Invalid configuration directory")?;
        fs::create_dir_all(directory).map_err(|error| error.to_string())?;
        let lock = File::open(directory).map_err(|error| error.to_string())?;
        rustix::fs::flock(&lock, rustix::fs::FlockOperation::LockExclusive)
            .map_err(|error| error.to_string())?;
        let mut drives = read_drives(&path)?;
        if let Some(existing) = drives
            .iter_mut()
            .find(|item| item.protocol == drive.protocol && item.source == drive.source)
        {
            *existing = drive.clone();
        } else {
            drives.push(drive.clone());
        }
        let mut file =
            tempfile::NamedTempFile::new_in(directory).map_err(|error| error.to_string())?;
        serde_json::to_writer_pretty(&mut file, &drives).map_err(|error| error.to_string())?;
        file.persist(path).map_err(|error| error.to_string())?;
        status(drive)
    })
    .await
}

#[tauri::command]
pub async fn network_drive_mount(
    launcher: tauri::State<'_, Launcher>,
    protocol: String,
    source: String,
    unmount: bool,
    password: Option<String>,
) -> Result<PathBuf, String> {
    let launcher = launcher.inner().clone();
    blocking(move || {
        let drive = read_drives(&config()?)?
            .into_iter()
            .find(|drive| {
                drive.protocol == protocol
                    && drive.source == source
                    && source_valid(&protocol, &source)
            })
            .ok_or("The network drive is not registered")?;
        if !unmount && !drive.username.is_empty() {
            let password = password.as_deref().ok_or("Enter the SMB password")?;
            if protocol != "cifs"
                || !account_valid(&drive.username)
                || !password_valid(password.as_bytes())
            {
                return Err("Invalid SMB credentials".to_owned());
            }
            launcher.smb(&source, &drive.username, password)?;
        } else {
            launcher.network(
                if unmount { "unmount" } else { "mount" },
                &protocol,
                &source,
            )?;
        }
        Ok(target(uid(), &protocol, &source))
    })
    .await
}

fn options(protocol: &str, uid: u32, gid: u32, account: Option<&str>) -> String {
    let options = "nosuid,nodev,noexec";
    if protocol == "nfs" {
        format!("{options},vers=4,retry=0")
    } else {
        let auth = match account {
            Some(account) => match account.split_once('\\') {
                Some((domain, user)) => format!("username={user},domain={domain}"),
                None => format!("username={account}"),
            },
            None => "guest,username=guest".to_owned(),
        };
        format!("{options},{auth},vers=3.0,uid={uid},gid={gid},file_mode=0600,dir_mode=0700")
    }
}

fn operate(args: &[String]) -> Result<(), String> {
    let (action, protocol, source, account) = match args {
        [action, protocol, source] => (action, protocol, source, None),
        [action, protocol, source, account]
            if action == "mount" && protocol == "cifs" && account_valid(account) =>
        {
            (action, protocol, source, Some(account.as_str()))
        }
        _ => return Err("Invalid network drive request".to_owned()),
    };
    if unsafe { libc::geteuid() } != 0
        || !source_valid(protocol, source)
        || !matches!(action.as_str(), "mount" | "unmount")
    {
        return Err(
            "Invalid network drive request or missing administrator authorization".to_owned(),
        );
    }
    let uid = std::env::var("PKEXEC_UID")
        .ok()
        .and_then(|value| value.parse::<u32>().ok())
        .filter(|uid| *uid != 0)
        .ok_or("Run the network helper through pkexec")?;
    let user = unsafe { libc::getpwuid(uid) };
    if user.is_null() {
        return Err("Could not identify the desktop user".to_owned());
    }
    let gid = unsafe { (*user).pw_gid };
    let target = target(uid, protocol, source);
    let parent = target.parent().ok_or("Invalid mountpoint")?;
    for directory in [
        Path::new("/var"),
        Path::new("/var/frostnova"),
        Path::new(ROOT),
        parent,
    ] {
        root_directory(directory)?;
    }
    let lock = File::open(ROOT).map_err(|error| error.to_string())?;
    rustix::fs::flock(&lock, rustix::fs::FlockOperation::LockExclusive)
        .map_err(|error| error.to_string())?;
    let types = mount_types(&target)?;
    let options = options(protocol, uid, gid, account);
    let mut command = Command::new("/usr/bin/timeout");
    command
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .stdin(Stdio::null());
    command.args(["--kill-after=5s", "30s"]);
    if action == "unmount" {
        if !expected_mount(&types, protocol) {
            return Err("The requested network drive is not mounted".to_owned());
        }
        command
            .args(["/usr/bin/umount", "--internal-only", "--no-mtab", "--"])
            .arg(&target);
    } else {
        if expected_mount(&types, protocol) {
            return Ok(());
        }
        if !types.is_empty() {
            return Err("The mountpoint is already occupied".to_owned());
        }
        root_directory(&target)?;
        if fs::read_dir(&target)
            .map_err(|error| error.to_string())?
            .next()
            .is_some()
        {
            return Err("Mount directory is not empty".to_owned());
        }
        if account.is_some() {
            let mut password = Vec::new();
            io::stdin()
                .take(256)
                .read_to_end(&mut password)
                .map_err(|_| "Could not read SMB password")?;
            command
                .env("PASSWD_FD", "0")
                .stdin(password_input(&password)?)
                .arg("/usr/sbin/mount.cifs")
                .arg(source)
                .arg(&target)
                .args(["-o", &options]);
        } else {
            command
                .args([
                    "/usr/bin/mount",
                    "--options-source",
                    "disable",
                    "--no-mtab",
                    "-t",
                    protocol,
                    "-o",
                    &options,
                    "--",
                    source,
                ])
                .arg(&target);
        }
    }
    let result = command.output().map_err(|error| error.to_string())?;
    if !result.status.success() {
        if account.is_some() {
            return Err("SMB mount failed. Check the account, password, share address and cifs-utils installation.".to_owned());
        }
        let message = String::from_utf8_lossy(&result.stderr);
        return Err(if message.trim().is_empty() {
            "The network drive operation timed out or failed".to_owned()
        } else {
            message.trim().to_owned()
        });
    }
    Ok(())
}

pub fn run_helper(args: Vec<String>) -> ExitCode {
    match operate(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_options_and_guest_bookmarks() {
        let old: Drive =
            serde_json::from_str(r#"{"protocol":"cifs","source":"//nas/share","name":"Public"}"#)
                .unwrap();
        assert!(old.username.is_empty());
        assert!(options("cifs", 1000, 100, None).contains(",guest,username=guest,"));
        assert!(account_valid(r"WORK\ada"));
        let opts = options("cifs", 1000, 100, Some(r"WORK\ada"));
        assert!(opts.contains(",username=ada,domain=WORK,"));
        assert!(!opts.contains("guest"));
        for invalid in ["", r"\ada", r"WORK\", r"a\b\c", "ada,uid=0", "ada\n"] {
            assert!(!account_valid(invalid));
        }
        assert!(password_valid(b"a,b=c %"));
        assert!(!password_valid(b"a\0b"));
        assert!(!password_valid(&[b'a'; 256]));
    }

    #[test]
    fn accepts_share_addresses_without_options_or_whitespace() {
        assert!(source_valid("nfs", "nas.example:/exports/docs"));
        assert!(source_valid("nfs", "[2001:db8::1]:/"));
        assert!(source_valid("cifs", "//nas.example/public$"));
        for source in [
            "//nas/share\n/dev/sda / ext4 defaults",
            "//nas/share,uid=0",
            "//-nas/share",
            "//nas/..",
            "//nas/a/b",
        ] {
            assert!(!source_valid("cifs", source));
        }
        assert_ne!(
            target(1000, "cifs", "//nas/share"),
            target(1001, "cifs", "//nas/share")
        );
    }
}
