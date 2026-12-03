use gtk::{gio, prelude::*};
use std::{fs, io, path::Path};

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
        return Err(io::Error::other("A folder cannot be placed inside itself"));
    }
    if cut {
        gio::File::for_path(source)
            .move_(
                &gio::File::for_path(&target),
                gio::FileCopyFlags::NOFOLLOW_SYMLINKS,
                gio::Cancellable::NONE,
                None,
            )
            .map_err(io::Error::other)
    } else {
        copy_tree(source, &target)
    }
}

fn copy_tree(source: &Path, target: &Path) -> io::Result<()> {
    if fs::symlink_metadata(source)?.is_dir() {
        fs::create_dir(target)?;
        for child in fs::read_dir(source)? {
            let child = child?;
            copy_tree(&child.path(), &target.join(child.file_name()))?;
        }
        Ok(())
    } else {
        gio::File::for_path(source)
            .copy(
                &gio::File::for_path(target),
                gio::FileCopyFlags::NOFOLLOW_SYMLINKS,
                gio::Cancellable::NONE,
                None,
            )
            .map_err(io::Error::other)
    }
}
