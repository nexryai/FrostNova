//! The Trash, shown as a directory-like view in the file browser.

use crate::{
    blocking,
    progress::{Progress, Reporter},
};
use std::path::{Path, PathBuf};
use tauri::ipc::Channel;
use trash::{TrashItem, os_limited};

/// The location the interface uses for the Trash view.
pub const TRASH: &str = "trash:///";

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

/// Lists trashed items with the paths of their records and files.
pub fn items() -> Vec<(TrashItem, PathBuf, PathBuf)> {
    os_limited::list()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|item| {
            let file = file_of(&item)?;
            let info = PathBuf::from(&item.id);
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
