use crate::{blocking, launcher::Launcher};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    os::unix::fs::{FileTypeExt, MetadataExt},
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
};

pub const MODE: &str = "--frostnova-storage";
const MOUNT_ROOT: &str = "/var/frostnova/mnt";

#[derive(Deserialize)]
struct Device {
    path: PathBuf,
    #[serde(rename = "type")]
    kind: String,
    rm: bool,
    hotplug: bool,
    tran: Option<String>,
    uuid: Option<String>,
    label: Option<String>,
    fstype: Option<String>,
    #[serde(default)]
    mountpoints: Vec<Option<PathBuf>>,
    #[serde(default)]
    children: Vec<Device>,
}

#[derive(Deserialize)]
struct Devices {
    blockdevices: Vec<Device>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Volume {
    uuid: String,
    label: String,
    filesystem: String,
    path: PathBuf,
    mountpoint: Option<PathBuf>,
    managed: bool,
}

fn valid_uuid(uuid: &str) -> bool {
    !uuid.is_empty()
        && uuid.len() <= 64
        && uuid
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
        && uuid.bytes().any(|byte| byte.is_ascii_hexdigit())
}

fn filesystem_options(filesystem: &str, uid: u32, gid: u32) -> Option<(&str, String)> {
    let mut options = "nosuid,nodev,noexec".to_owned();
    let kind = match filesystem {
        "ext2" | "ext3" | "ext4" | "btrfs" | "xfs" => filesystem,
        "iso9660" | "udf" => {
            options.push_str(",ro");
            filesystem
        }
        "vfat" | "exfat" | "ntfs" => {
            options.push_str(&format!(",uid={uid},gid={gid},umask=077"));
            if filesystem == "ntfs" {
                "ntfs3"
            } else {
                filesystem
            }
        }
        _ => return None,
    };
    Some((kind, options))
}

fn collect(device: Device, external: bool, volumes: &mut Vec<Volume>) {
    let external = external || device.rm || device.hotplug || device.tran.as_deref() == Some("usb");
    if external
        && matches!(device.kind.as_str(), "part" | "disk" | "rom")
        && let (Some(uuid), Some(filesystem)) = (device.uuid, device.fstype)
        && valid_uuid(&uuid)
        && filesystem_options(&filesystem, 0, 0).is_some()
    {
        let target = Path::new(MOUNT_ROOT).join(&uuid);
        let managed = device
            .mountpoints
            .iter()
            .flatten()
            .any(|path| *path == target);
        let mountpoint = if managed {
            Some(target)
        } else {
            device
                .mountpoints
                .into_iter()
                .flatten()
                .find(|path| path.is_absolute())
        };
        volumes.push(Volume {
            label: device
                .label
                .filter(|label| !label.is_empty())
                .unwrap_or_else(|| uuid.clone()),
            uuid,
            filesystem,
            path: device.path,
            mountpoint,
            managed,
        });
    }
    for child in device.children {
        collect(child, external, volumes);
    }
}

fn volumes() -> Result<Vec<Volume>, String> {
    let output = Command::new("/usr/bin/lsblk")
        .args([
            "--json",
            "--tree",
            "--paths",
            "--output",
            "PATH,TYPE,RM,HOTPLUG,TRAN,UUID,LABEL,FSTYPE,MOUNTPOINTS",
        ])
        .env_clear()
        .output()
        .map_err(|error| format!("Could not run lsblk: {error}"))?;
    if !output.status.success() {
        return Err("Could not list storage devices".to_owned());
    }
    let devices: Devices =
        serde_json::from_slice(&output.stdout).map_err(|error| error.to_string())?;
    Ok(external_volumes(devices))
}

fn external_volumes(devices: Devices) -> Vec<Volume> {
    let mut result = Vec::new();
    for device in devices.blockdevices {
        collect(device, false, &mut result);
    }
    // Cloned filesystems can have the same UUID and cannot share a mountpoint.
    result.sort_by(|a, b| a.uuid.cmp(&b.uuid));
    let mut index = 0;
    while index < result.len() {
        let count = result[index..].partition_point(|volume| volume.uuid == result[index].uuid);
        if count > 1 {
            result.drain(index..index + count);
        } else {
            index += 1;
        }
    }
    result
}

#[tauri::command]
pub async fn storage_volumes() -> Result<Vec<Volume>, String> {
    blocking(volumes).await
}

#[tauri::command]
pub async fn storage_mount(
    launcher: tauri::State<'_, Launcher>,
    uuid: String,
    unmount: bool,
) -> Result<(), String> {
    if !valid_uuid(&uuid) {
        return Err("Invalid filesystem UUID".to_owned());
    }
    let launcher = launcher.inner().clone();
    blocking(move || launcher.storage(&uuid, unmount)).await
}

/// pkexec must authorize an administrator before this mode runs.
pub fn run_helper(args: Vec<String>) -> ExitCode {
    match mount(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

pub(crate) fn root_directory(path: &Path) -> Result<(), String> {
    match fs::create_dir(path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error.to_string()),
    }
    let metadata = fs::symlink_metadata(path).map_err(|error| error.to_string())?;
    if !metadata.is_dir() || metadata.uid() != 0 || metadata.mode() & 0o022 != 0 {
        return Err(format!("Unsafe mount directory: {}", path.display()));
    }
    Ok(())
}

fn mount(args: &[String]) -> Result<(), String> {
    let [action, uuid] = args else {
        return Err("Invalid storage request".to_owned());
    };
    if unsafe { libc::geteuid() } != 0
        || !valid_uuid(uuid)
        || !matches!(action.as_str(), "mount" | "unmount")
    {
        return Err(
            "Storage helper requires administrator authorization and a valid request".to_owned(),
        );
    }
    let uid = std::env::var("PKEXEC_UID")
        .ok()
        .and_then(|value| value.parse::<u32>().ok())
        .filter(|uid| *uid != 0)
        .ok_or("Storage helper must be started by pkexec")?;
    // Resolve the real user's primary group without accepting mount options from IPC.
    let passwd = unsafe { libc::getpwuid(uid) };
    if passwd.is_null() {
        return Err("Could not identify the desktop user".to_owned());
    }
    let gid = unsafe { (*passwd).pw_gid };
    let base = Path::new(MOUNT_ROOT);
    for directory in [Path::new("/var"), Path::new("/var/frostnova"), base] {
        root_directory(directory)?;
    }
    let lock = File::open(base).map_err(|error| error.to_string())?;
    rustix::fs::flock(&lock, rustix::fs::FlockOperation::LockExclusive)
        .map_err(|error| error.to_string())?;
    let volume = volumes()?
        .into_iter()
        .find(|volume| &volume.uuid == uuid)
        .ok_or("External filesystem is no longer available")?;
    let target = base.join(uuid);
    // Do not cover an existing mount or operate on a stack of mounts at the same path.
    let mountinfo =
        fs::read_to_string("/proc/self/mountinfo").map_err(|error| error.to_string())?;
    let mount_count = mountinfo
        .lines()
        .filter(|line| line.split_ascii_whitespace().nth(4) == target.to_str())
        .count();
    let mut command = if action == "unmount" {
        if !volume.managed || mount_count != 1 {
            return Err("This filesystem is not mounted by FrostNova".to_owned());
        }
        let mut command = Command::new("/usr/bin/umount");
        command
            .args(["--internal-only", "--no-mtab", "--"])
            .arg(&target);
        command
    } else {
        if volume.mountpoint.is_some() || mount_count != 0 {
            return Err("This filesystem is already mounted".to_owned());
        }
        let source = fs::canonicalize(&volume.path).map_err(|error| error.to_string())?;
        let metadata = fs::metadata(&source).map_err(|error| error.to_string())?;
        if !source.starts_with("/dev") || !metadata.file_type().is_block_device() {
            return Err("Invalid block device".to_owned());
        }
        // lsblk may read cached udev data. Verify the current filesystem on
        // the device before mounting it under the requested UUID.
        let identity = Command::new("/usr/sbin/blkid")
            .args(["--probe", "--output", "export", "--"])
            .arg(&source)
            .env_clear()
            .output()
            .map_err(|error| error.to_string())?;
        let identity_text = String::from_utf8_lossy(&identity.stdout);
        if !identity.status.success()
            || !identity_text
                .lines()
                .any(|line| line.strip_prefix("UUID=") == Some(uuid.as_str()))
            || !identity_text
                .lines()
                .any(|line| line.strip_prefix("TYPE=") == Some(volume.filesystem.as_str()))
        {
            return Err("The filesystem identity changed or could not be verified".to_owned());
        }
        root_directory(&target)?;
        if fs::read_dir(&target)
            .map_err(|error| error.to_string())?
            .next()
            .is_some()
        {
            return Err("Mount directory is not empty".to_owned());
        }
        let (kind, options) =
            filesystem_options(&volume.filesystem, uid, gid).ok_or("Unsupported filesystem")?;
        let mut command = Command::new("/usr/bin/mount");
        command
            .args([
                "--internal-only",
                "--no-mtab",
                "-t",
                kind,
                "-o",
                &options,
                "--",
            ])
            .arg(source)
            .arg(&target);
        command
    };
    let result = command
        .env_clear()
        .stdin(Stdio::null())
        .output()
        .map_err(|error| error.to_string())?;
    if !result.status.success() {
        return Err(String::from_utf8_lossy(&result.stderr).trim().to_owned());
    }
    if action == "unmount" {
        let _ = fs::remove_dir(target);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_usb_partitions_and_only_manages_the_expected_mountpoint() {
        let devices = serde_json::from_str(r#"{"blockdevices":[
            {"path":"/dev/sda","type":"disk","rm":false,"hotplug":false,"tran":"usb","children":[
                {"path":"/dev/sda1","type":"part","rm":false,"hotplug":false,"uuid":"ABCD-1234","fstype":"vfat","mountpoints":[null,"/var/frostnova/mnt/ABCD-1234"]},
                {"path":"/dev/sda2","type":"part","rm":false,"hotplug":false,"uuid":"ABCD-5678","fstype":"exfat","mountpoints":["/run/media/user/drive"]}
            ]},
            {"path":"/dev/sdb","type":"disk","rm":false,"hotplug":false,"uuid":"ABCD-9999","fstype":"ext4"}
        ]}"#).unwrap();
        let volumes = external_volumes(devices);
        assert_eq!(volumes.len(), 2);
        assert!(volumes[0].managed);
        assert!(!volumes[1].managed);
        assert_eq!(
            volumes[1].mountpoint.as_deref(),
            Some(Path::new("/run/media/user/drive"))
        );
    }

    #[test]
    fn limits_mount_arguments_to_supported_filesystems_and_path_components() {
        assert!(valid_uuid("2026-12-03-07-00-00-00"));
        assert!(!valid_uuid("../1234"));
        assert!(!valid_uuid("--"));
        assert!(filesystem_options("nfs", 1000, 1000).is_none());
        assert_eq!(
            filesystem_options("ntfs", 1000, 1001).unwrap(),
            (
                "ntfs3",
                "nosuid,nodev,noexec,uid=1000,gid=1001,umask=077".to_owned()
            )
        );
    }
}
