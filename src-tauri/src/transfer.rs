use rustix::{
    fs::{CWD, RenameFlags, renameat_with},
    io::Errno,
};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt, symlink},
    path::Path,
};

/// Copies or moves `source` into `directory` without replacing existing files.
/// Progress reports processed bytes, completed items, and bytes actually copied.
pub fn transfer(
    source: &Path,
    directory: &Path,
    cut: bool,
    progress: &mut dyn FnMut(u64, u64, u64),
) -> io::Result<()> {
    let name = source
        .file_name()
        .ok_or_else(|| io::Error::other("Invalid source"))?;
    let target = directory.join(name);
    let metadata = fs::symlink_metadata(source)?;
    if metadata.is_dir()
        && directory
            .canonicalize()?
            .starts_with(source.canonicalize()?)
    {
        return Err(io::Error::other(
            "A directory cannot be placed inside itself",
        ));
    }
    if !cut {
        return copy_tree(source, &target, progress);
    }
    match renameat_with(CWD, source, CWD, &target, RenameFlags::NOREPLACE) {
        Ok(()) => {
            let (bytes, items) = measure(&target);
            progress(bytes, items, 0);
            Ok(())
        }
        Err(Errno::XDEV) => {
            // Moving across filesystems copies first and removes the source
            // only after the whole tree has been copied.
            copy_tree(source, &target, progress)?;
            if metadata.is_dir() {
                fs::remove_dir_all(source)
            } else {
                fs::remove_file(source)
            }
        }
        Err(error) => Err(error.into()),
    }
}

/// Renames `source` within its folder without replacing an existing item.
pub fn rename(source: &Path, name: &str) -> io::Result<()> {
    let parent = source
        .parent()
        .ok_or_else(|| io::Error::other("Invalid source"))?;
    renameat_with(CWD, source, CWD, parent.join(name), RenameFlags::NOREPLACE)?;
    Ok(())
}

/// Returns the bytes in regular files and the number of items under `path`,
/// without following symbolic links.
pub fn measure(path: &Path) -> (u64, u64) {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return (0, 0);
    };
    if !metadata.is_dir() {
        return (
            if metadata.is_file() {
                metadata.len()
            } else {
                0
            },
            1,
        );
    }
    let mut total = (0, 1);
    for child in fs::read_dir(path).into_iter().flatten().flatten() {
        let (bytes, items) = measure(&child.path());
        total.0 += bytes;
        total.1 += items;
    }
    total
}

/// Removes `path` and everything below it, reporting each removed item.
/// Symbolic links are removed themselves and never followed.
pub fn remove_tree(path: &Path, progress: &mut dyn FnMut(u64, u64)) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.is_dir() {
        for child in fs::read_dir(path)? {
            remove_tree(&child?.path(), progress)?;
        }
        fs::remove_dir(path)?;
        progress(0, 1);
    } else {
        fs::remove_file(path)?;
        progress(
            if metadata.is_file() {
                metadata.len()
            } else {
                0
            },
            1,
        );
    }
    Ok(())
}

fn copy_tree(
    source: &Path,
    target: &Path,
    progress: &mut dyn FnMut(u64, u64, u64),
) -> io::Result<()> {
    let metadata = fs::symlink_metadata(source)?;
    let kind = metadata.file_type();
    if kind.is_dir() {
        fs::create_dir(target)?;
        for child in fs::read_dir(source)? {
            let child = child?;
            copy_tree(&child.path(), &target.join(child.file_name()), progress)?;
        }
        progress(0, 1, 0);
        fs::set_permissions(target, metadata.permissions())
    } else if kind.is_symlink() {
        symlink(fs::read_link(source)?, target)?;
        progress(0, 1, 0);
        Ok(())
    } else if kind.is_file() {
        let mut input = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(source)?;
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(metadata.permissions().mode() & 0o7777)
            .open(target)?;
        let mut buffer = vec![0; 1024 * 1024];
        loop {
            let length = match input.read(&mut buffer) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                result => result?,
            };
            if length == 0 {
                break;
            }
            output.write_all(&buffer[..length])?;
            progress(length as u64, 0, length as u64);
        }
        progress(0, 1, 0);
        sync_times(&output, &metadata)
    } else {
        Err(io::Error::other("Special files cannot be copied"))
    }
}

fn sync_times(file: &File, metadata: &fs::Metadata) -> io::Result<()> {
    let mut times = fs::FileTimes::new();
    if let Ok(modified) = metadata.modified() {
        times = times.set_modified(modified);
    }
    if let Ok(accessed) = metadata.accessed() {
        times = times.set_accessed(accessed);
    }
    file.set_times(times)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_and_moves_without_replacing() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source");
        let target = root.path().join("target");
        fs::create_dir_all(source.join("nested")).unwrap();
        fs::create_dir(&target).unwrap();
        fs::write(source.join("nested/file.txt"), b"hello").unwrap();
        symlink("nested/file.txt", source.join("link")).unwrap();

        let mut copied = 0;
        transfer(&source, &target, false, &mut |_, _, bytes| {
            copied += bytes;
        })
        .unwrap();
        assert_eq!(copied, 5);
        assert_eq!(
            fs::read(target.join("source/nested/file.txt")).unwrap(),
            b"hello"
        );
        assert!(
            fs::symlink_metadata(target.join("source/link"))
                .unwrap()
                .is_symlink()
        );
        assert!(transfer(&source, &target, false, &mut |_, _, _| {}).is_err());
        assert!(transfer(&source, &target, true, &mut |_, _, _| {}).is_err());
        assert!(source.exists());
        assert!(transfer(&source, &source.join("nested"), true, &mut |_, _, _| {}).is_err());

        fs::remove_dir_all(target.join("source")).unwrap();
        transfer(&source, &target, true, &mut |bytes, items, copied| {
            assert_eq!((bytes, items, copied), (5, 4, 0));
        })
        .unwrap();
        assert!(!source.exists());
        assert!(target.join("source/nested/file.txt").is_file());
        assert_eq!(measure(&target.join("source")), (5, 4));
        let mut removed = (0, 0);
        remove_tree(&target.join("source"), &mut |bytes, items| {
            removed.0 += bytes;
            removed.1 += items;
        })
        .unwrap();
        assert_eq!(removed, (5, 4));
        assert!(!target.join("source").exists());
    }

    #[test]
    fn renames_without_replacing() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("a"), b"a").unwrap();
        fs::write(root.path().join("b"), b"b").unwrap();
        assert!(rename(&root.path().join("a"), "b").is_err());
        rename(&root.path().join("a"), "c").unwrap();
        assert_eq!(fs::read(root.path().join("c")).unwrap(), b"a");
    }
}
