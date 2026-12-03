use crate::blocking;
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Photo,
    Audio,
    Video,
    Archive,
    Pdf,
}

pub fn kind(path: &Path) -> Option<Kind> {
    let name = path.file_name()?;
    if crate::archive_name::split(name).is_some() {
        return Some(Kind::Archive);
    }
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "avif" | "bmp" | "ico" => Some(Kind::Photo),
        "mp3" | "flac" | "wav" | "ogg" | "opus" | "m4a" | "aac" => Some(Kind::Audio),
        "mp4" | "mkv" | "webm" | "mov" | "avi" | "ts" | "ogv" => Some(Kind::Video),
        "pdf" => Some(Kind::Pdf),
        _ => None,
    }
}

/// Converts a path to the string form used by the interface.
pub fn text(path: &Path) -> Result<String, String> {
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| "This path is not valid UTF-8".to_owned())
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Launch {
    directory: String,
    file: Option<String>,
}

impl Launch {
    pub fn new(requested: Option<PathBuf>) -> Self {
        let home = home();
        let requested = requested.map(|path| {
            if path.is_relative() {
                std::env::current_dir()
                    .unwrap_or_else(|_| home.clone())
                    .join(path)
            } else {
                path
            }
        });
        let file = requested.clone().filter(|path| path.is_file());
        let directory = match (&requested, &file) {
            (_, Some(file)) => file.parent().map(Path::to_owned),
            (Some(path), None) if path.is_dir() => Some(path.clone()),
            _ => None,
        }
        .unwrap_or(home);
        Self {
            directory: directory.to_string_lossy().into_owned(),
            file: file.and_then(|path| path.to_str().map(str::to_owned)),
        }
    }
}

fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"))
}

#[tauri::command]
pub fn launch(state: tauri::State<'_, Launch>) -> Launch {
    state.inner().clone()
}

#[derive(Serialize)]
pub struct Place {
    label: &'static str,
    icon: &'static str,
    path: String,
}

#[tauri::command]
pub fn places() -> Vec<Place> {
    let home = home();
    let mut places = vec![("Home", "home", Some(home.clone()))];
    places.extend([
        ("Desktop", "desktop", dirs::desktop_dir()),
        ("Documents", "documents", dirs::document_dir()),
        (
            "Downloads",
            "downloads",
            dirs::download_dir().or_else(|| Some(home.join("Downloads"))),
        ),
        ("Pictures", "pictures", dirs::picture_dir()),
        ("Music", "music", dirs::audio_dir()),
        ("Videos", "videos", dirs::video_dir()),
        ("Public", "public", dirs::public_dir()),
        ("Templates", "templates", dirs::template_dir()),
    ]);
    places.push(("File System", "root", Some(PathBuf::from("/"))));
    places
        .into_iter()
        .enumerate()
        .filter_map(|(index, (label, icon, path))| {
            let path = path?;
            let shown = index == 0 || icon == "root" || (path.is_dir() && path != home);
            if !shown {
                return None;
            }
            Some(Place {
                label,
                icon,
                path: path.to_str()?.to_owned(),
            })
        })
        .collect()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    name: String,
    path: String,
    directory: bool,
    symlink: bool,
    kind: Option<Kind>,
    mime: String,
    size: u64,
    modified: Option<u64>,
    added: Option<u64>,
    place_icon: Option<&'static str>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Listing {
    path: String,
    parent: Option<String>,
    entries: Vec<Entry>,
    downloads: bool,
    disk: Option<DiskUsage>,
    /// Items whose names cannot be represented in the interface.
    skipped: usize,
}

#[derive(Serialize)]
struct DiskUsage {
    total: u64,
    used: u64,
}

fn disk_usage(directory: &Path) -> Option<DiskUsage> {
    let stats = rustix::fs::statvfs(directory).ok()?;
    let total = stats.f_blocks.checked_mul(stats.f_frsize)?;
    if total == 0 {
        return None;
    }
    // Free blocks include any reserved blocks; those are not used space.
    let used = stats
        .f_blocks
        .saturating_sub(stats.f_bfree)
        .checked_mul(stats.f_frsize)?;
    Some(DiskUsage { total, used })
}

fn timestamp(time: std::io::Result<std::time::SystemTime>) -> Option<u64> {
    time.ok()?
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|time| time.as_millis() as u64)
}

fn entry(path: PathBuf, name: String, places: &[Place], resolved_parent: Option<&Path>) -> Entry {
    let link = fs::symlink_metadata(&path);
    let metadata = fs::metadata(&path).or(link.as_ref().map(Clone::clone).map_err(|_| ()));
    let directory = metadata.as_ref().is_ok_and(fs::Metadata::is_dir);
    let modified = metadata
        .as_ref()
        .ok()
        .and_then(|metadata| timestamp(metadata.modified()));
    let added = link
        .as_ref()
        .ok()
        .and_then(|metadata| timestamp(metadata.created()))
        .or(modified);
    let place_icon = if directory {
        let resolved = resolved_parent.map(|parent| parent.join(&name));
        places
            .iter()
            .find(|place| {
                let special = Path::new(&place.path);
                special == path || resolved.as_deref() == Some(special)
            })
            .map(|place| place.icon)
    } else {
        None
    };
    let mime = if directory {
        "inode/directory".to_owned()
    } else {
        mime_guess::from_path(&path)
            .first_raw()
            .unwrap_or("application/octet-stream")
            .to_owned()
    };
    Entry {
        kind: (!directory).then(|| kind(&path)).flatten(),
        symlink: link.is_ok_and(|link| link.is_symlink()),
        size: metadata.as_ref().map_or(0, fs::Metadata::len),
        modified,
        added,
        place_icon,
        path: path.to_string_lossy().into_owned(),
        directory,
        mime,
        name,
    }
}

#[tauri::command]
pub async fn list_directory(path: String, hidden: bool) -> Result<Listing, String> {
    blocking(move || {
        let directory = PathBuf::from(&path);
        let children = fs::read_dir(&directory).map_err(|error| error.to_string())?;
        let special_places = places();
        let resolved_parent = directory.canonicalize().ok();
        let downloads = special_places.iter().any(|place| {
            let special = Path::new(&place.path);
            place.icon == "downloads"
                && (special == directory
                    || resolved_parent.as_ref().is_some_and(|parent| {
                        special
                            .canonicalize()
                            .as_ref()
                            .is_ok_and(|special| special == parent)
                    }))
        });
        let mut skipped = 0;
        let mut entries: Vec<_> = children
            .filter_map(Result::ok)
            .filter_map(|child| {
                let Ok(name) = child.file_name().into_string() else {
                    skipped += 1;
                    return None;
                };
                (hidden || !name.starts_with('.')).then(|| {
                    entry(
                        child.path(),
                        name,
                        &special_places,
                        resolved_parent.as_deref(),
                    )
                })
            })
            .collect();
        entries.sort_by(|a, b| {
            let order = if downloads {
                b.added.cmp(&a.added)
            } else {
                b.directory.cmp(&a.directory)
            };
            order
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                .then_with(|| a.name.cmp(&b.name))
        });
        Ok(Listing {
            parent: directory.parent().and_then(Path::to_str).map(str::to_owned),
            path,
            entries,
            downloads,
            disk: disk_usage(&directory),
            skipped,
        })
    })
    .await
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Resolved {
    path: String,
    directory: bool,
}

/// Resolves a location typed by the user against the current folder.
#[tauri::command]
pub fn resolve_location(text: String, base: String) -> Result<Resolved, String> {
    let text = text.trim();
    let path = if text == "~" {
        home()
    } else if let Some(rest) = text.strip_prefix("~/") {
        home().join(rest)
    } else {
        Path::new(&base).join(text)
    };
    let mut resolved = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::ParentDir => {
                resolved.pop();
            }
            std::path::Component::CurDir => {}
            part => resolved.push(part),
        }
    }
    if resolved.symlink_metadata().is_err() {
        return Err(format!("{} does not exist", resolved.display()));
    }
    Ok(Resolved {
        directory: resolved.is_dir(),
        path: self::text(&resolved)?,
    })
}

pub fn valid_name(name: &str) -> Result<&str, String> {
    if name.trim().is_empty() || matches!(name, "." | "..") || name.contains(['/', '\0']) {
        Err("Enter a single file or directory name".to_owned())
    } else {
        Ok(name)
    }
}

#[tauri::command]
pub async fn create_folder(directory: String, name: String) -> Result<(), String> {
    blocking(move || {
        let name = valid_name(&name)?;
        fs::create_dir(Path::new(&directory).join(name)).map_err(|error| error.to_string())
    })
    .await
}

#[tauri::command]
pub async fn rename_entry(path: String, name: String) -> Result<(), String> {
    blocking(move || {
        let name = valid_name(&name)?;
        let source = Path::new(&path);
        if source.file_name().and_then(|current| current.to_str()) == Some(name) {
            return Ok(());
        }
        crate::transfer::rename(source, name).map_err(|error| error.to_string())
    })
    .await
}

#[tauri::command]
pub async fn trash_entry(path: String) -> Result<(), String> {
    blocking(move || trash::delete(&path).map_err(|error| error.to_string())).await
}

/// Deletes an item without moving it to the Trash.
///
/// Folders are removed with their contents. Symbolic links are removed
/// themselves and never followed.
#[tauri::command]
pub async fn delete_entry(path: String) -> Result<(), String> {
    blocking(move || {
        let path = PathBuf::from(path);
        if !path.is_absolute() || path.parent().is_none() || path == home() {
            return Err("This item cannot be deleted".to_owned());
        }
        let metadata = fs::symlink_metadata(&path).map_err(|error| error.to_string())?;
        if metadata.is_dir() {
            fs::remove_dir_all(&path)
        } else {
            fs::remove_file(&path)
        }
        .map_err(|error| error.to_string())
    })
    .await
}

/// Copies or moves items into `directory`, and returns one message per failure.
///
/// Drops skip items that are already in the destination folder, which lets
/// a drag that ends where it started cancel itself.
#[tauri::command]
pub async fn transfer_entries(
    sources: Vec<String>,
    directory: String,
    cut: bool,
    drop: bool,
) -> Result<Vec<String>, String> {
    blocking(move || {
        let directory = PathBuf::from(directory);
        let canonical = directory
            .canonicalize()
            .unwrap_or_else(|_| directory.clone());
        let mut failures = Vec::new();
        for source in sources.iter().map(PathBuf::from) {
            if drop {
                let same_parent = source.parent().is_some_and(|parent| {
                    parent == directory || parent.canonicalize().is_ok_and(|path| path == canonical)
                });
                let on_itself = source == directory
                    || (source.is_dir()
                        && source.canonicalize().is_ok_and(|path| path == canonical));
                if same_parent || on_itself {
                    continue;
                }
            }
            if let Err(error) = crate::transfer::transfer(&source, &directory, cut) {
                let name = source.file_name().unwrap_or_default().to_string_lossy();
                failures.push(format!("{name}: {error}"));
            }
        }
        Ok(failures)
    })
    .await
}

#[tauri::command]
pub async fn extract_archive(path: String, directory: String) -> Result<(), String> {
    blocking(move || {
        crate::archive::extract(Path::new(&path), Path::new(&directory))
            .map_err(|error| error.to_string())
    })
    .await
}

/// Opens a file in the default application.
#[tauri::command]
pub fn open_external(
    launcher: tauri::State<'_, crate::launcher::Launcher>,
    path: String,
) -> Result<(), String> {
    let path = PathBuf::from(path);
    if !path.is_absolute() || !path.is_file() {
        return Err("This item is unavailable or is not a regular file".to_owned());
    }
    launcher
        .open(&path)
        .map_err(|error| format!("Could not open the file: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_files_by_name() {
        assert_eq!(kind(Path::new("a/photo.JPG")), Some(Kind::Photo));
        assert_eq!(kind(Path::new("clip.webm")), Some(Kind::Video));
        assert_eq!(kind(Path::new("song.flac")), Some(Kind::Audio));
        assert_eq!(kind(Path::new("backup.tar.gz")), Some(Kind::Archive));
        assert_eq!(kind(Path::new(".zip")), None);
        assert_eq!(kind(Path::new("notes.txt")), None);
    }

    #[test]
    fn rejects_paths_as_names() {
        for name in ["", " ", ".", "..", "a/b", "a\0b"] {
            assert!(valid_name(name).is_err(), "{name:?}");
        }
        assert!(valid_name("report.txt").is_ok());
    }

    #[test]
    fn deletes_without_following_links() {
        let root = tempfile::tempdir().unwrap();
        let outside = root.path().join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("keep.txt"), b"keep").unwrap();
        let folder = root.path().join("folder");
        fs::create_dir(&folder).unwrap();
        std::os::unix::fs::symlink(&outside, folder.join("link")).unwrap();
        let run = |path: &Path| {
            tauri::async_runtime::block_on(delete_entry(path.to_string_lossy().into_owned()))
        };

        run(&folder).unwrap();
        assert!(!folder.exists());
        assert!(outside.join("keep.txt").exists());
        assert!(run(Path::new("/")).is_err());
        assert!(run(Path::new("relative")).is_err());
    }

    #[test]
    fn resolves_relative_locations() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("a")).unwrap();
        let base = root.path().join("a").to_string_lossy().into_owned();
        let parent = resolve_location("..".to_owned(), base.clone()).unwrap();
        assert_eq!(parent.path, root.path().to_string_lossy());
        assert!(parent.directory);
        assert!(resolve_location("missing".to_owned(), base).is_err());
    }
}
