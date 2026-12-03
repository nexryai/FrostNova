use rustix::{
    fs::{CWD, RenameFlags, renameat_with},
    io::Errno,
};
use std::{
    fs::{self, File, OpenOptions},
    io,
    os::unix::fs::{OpenOptionsExt, PermissionsExt, symlink},
    path::Path,
};

/// Copies or moves `source` into `directory` without replacing existing files.
pub fn transfer(source: &Path, directory: &Path, cut: bool) -> io::Result<()> {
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
        return copy_tree(source, &target);
    }
    match renameat_with(CWD, source, CWD, &target, RenameFlags::NOREPLACE) {
        Ok(()) => Ok(()),
        Err(Errno::XDEV) => {
            // Moving across filesystems copies first and removes the source
            // only after the whole tree has been copied.
            copy_tree(source, &target)?;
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

fn copy_tree(source: &Path, target: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(source)?;
    let kind = metadata.file_type();
    if kind.is_dir() {
        fs::create_dir(target)?;
        for child in fs::read_dir(source)? {
            let child = child?;
            copy_tree(&child.path(), &target.join(child.file_name()))?;
        }
        fs::set_permissions(target, metadata.permissions())
    } else if kind.is_symlink() {
        symlink(fs::read_link(source)?, target)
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
        io::copy(&mut input, &mut output)?;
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

        transfer(&source, &target, false).unwrap();
        assert_eq!(
            fs::read(target.join("source/nested/file.txt")).unwrap(),
            b"hello"
        );
        assert!(
            fs::symlink_metadata(target.join("source/link"))
                .unwrap()
                .is_symlink()
        );
        assert!(transfer(&source, &target, false).is_err());
        assert!(transfer(&source, &target, true).is_err());
        assert!(source.exists());
        assert!(transfer(&source, &source.join("nested"), true).is_err());

        fs::remove_dir_all(target.join("source")).unwrap();
        transfer(&source, &target, true).unwrap();
        assert!(!source.exists());
        assert!(target.join("source/nested/file.txt").is_file());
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
