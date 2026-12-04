use crate::blocking;
use glib::{KeyFile, KeyFileFlags, translate::from_glib_full};
use gtk::gio::{AppInfo, prelude::AppInfoExt};
use std::{
    env,
    ffi::CString,
    fs,
    io::{ErrorKind, Write},
    os::unix::ffi::OsStrExt,
    path::Path,
};

const ID: &str = "me.nexryai.frostnova.desktop";
const DIRECTORY: &str = "inode/directory";
const ENTRY: &str = include_str!("../../assets/me.nexryai.frostnova.desktop");

unsafe extern "C" {
    fn g_desktop_app_info_new_from_filename(filename: *const libc::c_char) -> *mut libc::c_void;
}

fn is_default() -> bool {
    AppInfo::default_for_type(DIRECTORY, false).is_some_and(|app| app.id().as_deref() == Some(ID))
}

fn lookup() -> Option<AppInfo> {
    AppInfo::all()
        .into_iter()
        .find(|app| app.id().as_deref() == Some(ID))
}

fn desktop_exec(executable: &Path) -> Result<String, String> {
    let path = executable
        .to_str()
        .filter(|path| !path.contains('%') && !path.chars().any(char::is_control))
        .ok_or("The executable path cannot be written in a desktop entry")?;
    // Older xdg-open versions do not reliably parse quoted commands.
    if path
        .bytes()
        .all(|ch| ch.is_ascii_alphanumeric() || b"/._-".contains(&ch))
    {
        return Ok(format!("{path} %f"));
    }
    // Desktop Exec quoting is separate from the key file's own escaping.
    let mut exec = String::from("\"");
    for ch in path.chars() {
        match ch {
            '\\' | '"' | '`' | '$' => exec.push('\\'),
            _ => (),
        }
        exec.push(ch);
    }
    exec.push_str("\" %f");
    Ok(exec)
}

fn install_entry() -> Result<AppInfo, String> {
    let directory = dirs::data_dir()
        .ok_or("The desktop applications directory is unavailable")?
        .join("applications");
    let path = directory.join(ID);
    let executable = env::current_exe().map_err(|error| error.to_string())?;
    let entry = KeyFile::new();
    entry
        .load_from_data(ENTRY, KeyFileFlags::NONE)
        .map_err(|error| error.to_string())?;
    entry.set_string("Desktop Entry", "Exec", &desktop_exec(&executable)?);
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let mut file = tempfile::NamedTempFile::new_in(directory).map_err(|error| error.to_string())?;
    file.write_all(entry.to_data().as_bytes())
        .map_err(|error| error.to_string())?;
    if let Err(error) = file.persist_noclobber(&path)
        && error.error.kind() != ErrorKind::AlreadyExists
    {
        return Err(format!(
            "Could not install {}: {}",
            path.display(),
            error.error
        ));
    }

    // Read the new entry directly; GIO's directory monitor may not have picked it up yet.
    let filename = CString::new(path.as_os_str().as_bytes()).map_err(|error| error.to_string())?;
    let app: Option<AppInfo> =
        unsafe { from_glib_full(g_desktop_app_info_new_from_filename(filename.as_ptr()).cast()) };
    app.ok_or_else(|| format!("Could not load {}", path.display()))
}

#[tauri::command]
pub async fn is_default_file_manager() -> Result<bool, String> {
    blocking(|| Ok(is_default())).await
}

#[tauri::command]
pub async fn set_default_file_manager() -> Result<(), String> {
    blocking(|| {
        if is_default() {
            return Ok(());
        }
        let app = lookup().map_or_else(install_entry, Ok)?;
        app.set_as_default_for_type(DIRECTORY)
            .map_err(|error| error.to_string())?;
        if !is_default() {
            return Err("The desktop still reports a different default for folders".into());
        }
        Ok(())
    })
    .await
}
