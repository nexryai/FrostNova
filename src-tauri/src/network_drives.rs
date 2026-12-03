use crate::{blocking, launcher::Launcher, storage::root_directory};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fmt::Write as _,
    fs::{self, File},
    io::{self, Write},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
};

pub const MODE: &str = "--frostnova-network-drive";
const ROOT: &str = "/var/frostnova/network";
const FSTAB: &str = "/etc/fstab";

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Drive {
    name: String,
    protocol: String,
    source: String,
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
        .ok_or_else(|| "The configuration folder is unavailable".to_owned())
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
pub async fn add_network_drive(
    launcher: tauri::State<'_, Launcher>,
    drive: Drive,
    fstab: bool,
) -> Result<Status, String> {
    let launcher = launcher.inner().clone();
    blocking(move || {
        let drive = Drive {
            name: drive.name.trim().to_owned(),
            source: drive.source.trim().to_owned(),
            protocol: drive.protocol,
        };
        if drive.name.is_empty()
            || drive.name.len() > 200
            || !source_valid(&drive.protocol, &drive.source)
        {
            return Err("Enter a name and a valid network share address.".to_owned());
        }
        let path = config()?;
        let directory = path.parent().ok_or("Invalid configuration folder")?;
        fs::create_dir_all(directory).map_err(|error| error.to_string())?;
        let lock = File::open(directory).map_err(|error| error.to_string())?;
        rustix::fs::flock(&lock, rustix::fs::FlockOperation::LockExclusive)
            .map_err(|error| error.to_string())?;
        let mut drives = read_drives(&path)?;
        if let Some(existing) = drives
            .iter_mut()
            .find(|item| item.protocol == drive.protocol && item.source == drive.source)
        {
            existing.name.clone_from(&drive.name);
        } else {
            drives.push(drive.clone());
        }
        let mut file =
            tempfile::NamedTempFile::new_in(directory).map_err(|error| error.to_string())?;
        serde_json::to_writer_pretty(&mut file, &drives).map_err(|error| error.to_string())?;
        if fstab {
            launcher.network("fstab", &drive.protocol, &drive.source)?;
        }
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
) -> Result<PathBuf, String> {
    let launcher = launcher.inner().clone();
    blocking(move || {
        if !source_valid(&protocol, &source)
            || !read_drives(&config()?)?
                .iter()
                .any(|drive| drive.protocol == protocol && drive.source == source)
        {
            return Err("The network drive is not registered".to_owned());
        }
        launcher.network(
            if unmount { "unmount" } else { "mount" },
            &protocol,
            &source,
        )?;
        Ok(target(uid(), &protocol, &source))
    })
    .await
}

fn options(protocol: &str, uid: u32, gid: u32) -> String {
    let options = "nosuid,nodev,noexec";
    if protocol == "nfs" {
        format!("{options},vers=4,retry=0")
    } else {
        format!(
            "{options},guest,username=guest,vers=3.0,uid={uid},gid={gid},file_mode=0600,dir_mode=0700"
        )
    }
}

fn register_fstab(
    source: &str,
    target: &Path,
    protocol: &str,
    options: &str,
) -> Result<(), String> {
    let path = Path::new(FSTAB);
    let metadata = fs::symlink_metadata(path).map_err(|error| error.to_string())?;
    if !metadata.is_file() || metadata.uid() != 0 || metadata.mode() & 0o022 != 0 {
        return Err("Unsafe /etc/fstab".to_owned());
    }
    let contents = fs::read_to_string(path).map_err(|error| error.to_string())?;
    let line = format!(
        "{source}\t{}\t{protocol}\t{options},noauto,_netdev\t0\t0",
        target.display()
    );
    if fstab_contains(&contents, target, &line)? {
        return Ok(());
    }
    let mut file = tempfile::NamedTempFile::new_in("/etc").map_err(|error| error.to_string())?;
    rustix::fs::fchown(
        file.as_file(),
        None,
        Some(rustix::fs::Gid::from_raw(metadata.gid())),
    )
    .map_err(|error| error.to_string())?;
    file.as_file()
        .set_permissions(metadata.permissions())
        .map_err(|error| error.to_string())?;
    writeln!(file, "{}\n{line}", contents.trim_end_matches('\n'))
        .map_err(|error| error.to_string())?;
    file.as_file()
        .sync_all()
        .map_err(|error| error.to_string())?;
    if fs::read_to_string(path).map_err(|error| error.to_string())? != contents {
        return Err("/etc/fstab changed while it was being updated. Try again.".to_owned());
    }
    file.persist(path).map_err(|error| error.to_string())?;
    Ok(())
}

fn fstab_contains(contents: &str, target: &Path, expected: &str) -> Result<bool, String> {
    for entry in contents
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with('#'))
    {
        if entry.split_ascii_whitespace().nth(1) == target.to_str() {
            if entry
                .split_ascii_whitespace()
                .eq(expected.split_ascii_whitespace())
            {
                return Ok(true);
            }
            return Err("This mountpoint already has a different /etc/fstab entry".to_owned());
        }
    }
    Ok(false)
}

fn operate(args: &[String]) -> Result<(), String> {
    let [action, protocol, source] = args else {
        return Err("Invalid network drive request".to_owned());
    };
    if unsafe { libc::geteuid() } != 0
        || !source_valid(protocol, source)
        || !matches!(action.as_str(), "mount" | "unmount" | "fstab")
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
    let options = options(protocol, uid, gid);
    if action == "fstab" {
        if types.is_empty() {
            root_directory(&target)?;
        } else if !expected_mount(&types, protocol) {
            return Err("The mountpoint is already occupied".to_owned());
        }
        return register_fstab(source, &target, protocol, &options);
    }
    let mut command = Command::new("/usr/bin/timeout");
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
    let result = command
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .stdin(Stdio::null())
        .output()
        .map_err(|error| error.to_string())?;
    if !result.status.success() {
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
    fn fstab_registration_ignores_comments_and_refuses_conflicts() {
        let target = Path::new("/var/frostnova/network/1000/test");
        let entry = "nas:/share /var/frostnova/network/1000/test nfs noauto,_netdev 0 0";
        assert!(!fstab_contains(&format!("# {entry}\n"), target, entry).unwrap());
        assert!(fstab_contains(&entry.replace(' ', "\t"), target, entry).unwrap());
        assert!(
            fstab_contains(&entry.replace("nas:/share", "other:/share"), target, entry).is_err()
        );
    }

    #[test]
    fn accepts_share_addresses_without_options_or_fstab_separators() {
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
