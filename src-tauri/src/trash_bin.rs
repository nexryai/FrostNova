//! The Trash, shown as a directory-like view in the file browser.

use crate::{
    blocking,
    progress::{Progress, Reporter},
};
use rustix::fs::{CWD, RenameFlags, renameat_with};
use std::{
    ffi::OsString,
    fs::{self, DirBuilder, OpenOptions},
    io::{self, Write},
    os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, MetadataExt},
    },
    path::{Path, PathBuf},
};
use tauri::ipc::Channel;
use trash::{TrashItem, os_limited};

/// The location the interface uses for the Trash view.
pub const TRASH: &str = "trash:///";

fn home_trash() -> Option<PathBuf> {
    dirs::data_dir().map(|data| data.join("Trash"))
}

/// The existing directory where the home Trash lives or will be created.
pub fn files_location() -> io::Result<PathBuf> {
    let root = home_trash().ok_or_else(|| io::Error::other("The Trash is unavailable"))?;
    existing_directory(&root.join("files"))
}

fn existing_directory(path: &Path) -> io::Result<PathBuf> {
    for candidate in path.ancestors() {
        match fs::metadata(candidate) {
            Ok(metadata) if metadata.is_dir() => return Ok(candidate.to_owned()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Ok(_) => return Err(io::ErrorKind::NotADirectory.into()),
            Err(error) => return Err(error),
        }
    }
    Err(io::ErrorKind::NotFound.into())
}

pub fn move_to_trash(path: &Path) -> io::Result<()> {
    let root = home_trash().ok_or_else(|| io::Error::other("The Trash is unavailable"))?;
    move_to_home_trash(path, &root)
}

fn move_to_home_trash(path: &Path, root: &Path) -> io::Result<()> {
    let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    // Resolve the parent, but move the symlink itself when it is the final component.
    let source = path
        .parent()
        .ok_or(io::ErrorKind::InvalidInput)?
        .canonicalize()?
        .join(name);
    let files = root.join("files");
    let info = root.join("info");
    if fs::symlink_metadata(&source)?.dev() != fs::metadata(existing_directory(&files)?)?.dev() {
        return Err(io::ErrorKind::CrossesDevices.into());
    }

    let mut builder = DirBuilder::new();
    builder.recursive(true).mode(0o700);
    builder.create(&files)?;
    builder.create(&info)?;
    let original = glib::Uri::escape_bytes(source.as_os_str().as_bytes(), Some("/"));
    let date = glib::DateTime::now_local()
        .and_then(|date| date.format("%Y-%m-%dT%H:%M:%S"))
        .map_err(io::Error::other)?;

    let mut suffix = 0_u64;
    loop {
        suffix += 1;
        let mut candidate = OsString::from(name);
        if suffix > 1 {
            candidate.push(format!(".{suffix}"));
        }
        let mut record_name = candidate.clone();
        record_name.push(".trashinfo");
        let record = info.join(record_name);
        let mut metadata = match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&record)
        {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        };
        let result = writeln!(
            metadata,
            "[Trash Info]\nPath={original}\nDeletionDate={date}"
        )
        .and_then(|()| {
            // A rename cannot copy across devices, even if a mount changes
            // after the device check.
            renameat_with(
                CWD,
                &source,
                CWD,
                files.join(candidate),
                RenameFlags::NOREPLACE,
            )
            .map_err(io::Error::from)
        });
        if let Err(error) = result {
            fs::remove_file(record)?;
            if error.kind() == io::ErrorKind::AlreadyExists {
                continue;
            }
            return Err(error);
        }
        return Ok(());
    }
}

/// Returns the file that holds a trashed item, from its `.trashinfo` path.
fn file_of(item: &TrashItem) -> Option<PathBuf> {
    let info = Path::new(&item.id);
    Some(
        info.parent()?
            .parent()?
            .join("files")
            .join(info.file_stem()?),
    )
}

/// Lists items from the home Trash with the paths of their records and files.
pub fn items() -> Vec<(TrashItem, PathBuf, PathBuf)> {
    let Some(info_dir) = home_trash().map(|root| root.join("info")) else {
        return Vec::new();
    };
    os_limited::list()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|item| {
            let info = PathBuf::from(&item.id);
            if info.parent() != Some(info_dir.as_path()) {
                return None;
            }
            let file = file_of(&item)?;
            Some((item, info, file))
        })
        .collect()
}

/// Returns the record and file paths of every trashed item.
pub fn records() -> Vec<(PathBuf, PathBuf)> {
    items()
        .into_iter()
        .map(|(_, info, file)| (info, file))
        .collect()
}

/// Restores trashed items to their original locations and returns one
/// message per failure. Existing items are never replaced.
#[tauri::command]
pub async fn restore_trash(paths: Vec<String>) -> Result<Vec<String>, String> {
    blocking(move || {
        let items = items();
        let mut failures = Vec::new();
        for path in paths.iter().map(Path::new) {
            let Some((item, _, _)) = items.iter().find(|(_, _, file)| file == path) else {
                failures.push(format!("{}: not in the Trash", path.display()));
                continue;
            };
            let name = item.name.to_string_lossy().into_owned();
            if let Err(error) = os_limited::restore_all([item.clone()]) {
                let message = match error {
                    trash::Error::RestoreCollision { .. } => {
                        "an item with this name already exists in the original location".to_owned()
                    }
                    error => error.to_string(),
                };
                failures.push(format!("{name}: {message}"));
            }
        }
        Ok(failures)
    })
    .await
}

/// Permanently deletes everything in the Trash.
#[tauri::command]
pub async fn empty_trash(progress: Channel<Progress>) -> Result<Vec<String>, String> {
    blocking(move || {
        let items = items();
        let (bytes, count) = items
            .iter()
            .map(|(_, _, file)| crate::transfer::measure(file))
            .fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
        let mut reporter = Reporter::new(progress, bytes, count);
        let mut failures = Vec::new();
        for (item, info, file) in &items {
            let name = item.name.to_string_lossy().into_owned();
            reporter.current(&name);
            let removed = match crate::transfer::remove_tree(file, &mut |bytes, items| {
                reporter.advance(bytes, items);
            }) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
                _ => std::fs::remove_file(info),
            };
            if let Err(error) = removed {
                failures.push(format!("{name}: {error}"));
            }
        }
        reporter.finish();
        Ok(failures)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_local_items_without_replacing_existing_trash_files() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("Trash");
        let source = directory.path().join("a b");
        fs::create_dir_all(root.join("files")).unwrap();
        fs::write(root.join("files/a b"), "already trashed").unwrap();
        fs::write(&source, "new").unwrap();

        move_to_home_trash(&source, &root).unwrap();

        assert!(!source.exists());
        assert_eq!(
            fs::read_to_string(root.join("files/a b")).unwrap(),
            "already trashed"
        );
        assert_eq!(fs::read_to_string(root.join("files/a b.2")).unwrap(), "new");
        assert!(!root.join("info/a b.trashinfo").exists());
        let record = fs::read_to_string(root.join("info/a b.2.trashinfo")).unwrap();
        assert!(record.starts_with("[Trash Info]\nPath="));
        assert!(record.contains("/a%20b\nDeletionDate="));
    }

    #[test]
    fn rejects_other_devices_but_moves_local_symlinks() {
        let directory = tempfile::tempdir().unwrap();
        let other_device = Path::new("/dev/shm");
        if !fs::metadata(other_device)
            .is_ok_and(|metadata| metadata.dev() != fs::metadata(directory.path()).unwrap().dev())
        {
            return;
        }
        let external = tempfile::NamedTempFile::new_in(other_device).unwrap();
        let root = directory.path().join("data/Trash");

        let error = move_to_home_trash(external.path(), &root).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::CrossesDevices);
        assert!(external.path().exists());
        assert!(!root.exists());

        let link = directory.path().join("link");
        std::os::unix::fs::symlink(external.path(), &link).unwrap();
        move_to_home_trash(&link, &root).unwrap();
        assert!(fs::symlink_metadata(&link).is_err());
        assert_eq!(
            fs::read_link(root.join("files/link")).unwrap(),
            external.path()
        );
        assert!(external.path().exists());
    }
}
