use gtk::{Clipboard, TargetEntry, TargetFlags, gdk};
use std::cell::RefCell;
use tauri::{AppHandle, Emitter};

thread_local! {
    static OWNER: RefCell<Option<String>> = const { RefCell::new(None) };
}

struct Ownership(AppHandle, String);

impl Drop for Ownership {
    fn drop(&mut self) {
        OWNER.with_borrow_mut(|owner| {
            if owner.as_ref() == Some(&self.1) {
                *owner = None;
            }
        });
        let _ = self.0.emit("file-clipboard-lost", &self.1);
    }
}

#[tauri::command]
pub fn copy_files(app: AppHandle, paths: Vec<String>, cut: bool, id: String) -> Result<(), String> {
    let uris = paths
        .iter()
        .map(|path| {
            tauri::Url::from_file_path(path)
                .map(String::from)
                .map_err(|()| "Expected an absolute path")
        })
        .collect::<Result<Vec<_>, _>>()?;
    let operation = if cut { "cut" } else { "copy" };
    let files = format!("{operation}\n{}", uris.join("\n"));
    let text = paths.join("\n");
    let targets = [
        "text/uri-list",
        "x-special/gnome-copied-files",
        "application/x-kde-cutselection",
        "text/plain;charset=utf-8",
        "UTF8_STRING",
        "text/plain",
    ]
    .iter()
    .enumerate()
    .map(|(index, mime)| TargetEntry::new(mime, TargetFlags::empty(), index as u32))
    .collect::<Vec<_>>();
    let ownership = Ownership(app, id.clone());
    let clipboard = Clipboard::get(&gdk::SELECTION_CLIPBOARD);
    if !clipboard.set_with_data(&targets, move |_, data, index| {
        let _keep_alive = &ownership;
        match index {
            0 => {
                data.set_uris(&uris.iter().map(String::as_str).collect::<Vec<_>>());
            }
            1 => data.set(&data.target(), 8, files.as_bytes()),
            2 => data.set(&data.target(), 8, if cut { b"1" } else { b"0" }),
            _ => data.set(&data.target(), 8, text.as_bytes()),
        }
    }) {
        return Err("Could not set the desktop clipboard".into());
    }
    OWNER.set(Some(id));
    Ok(())
}

#[tauri::command]
pub fn clear_file_clipboard(id: String) {
    if OWNER.with_borrow(|owner| owner.as_ref() == Some(&id)) {
        Clipboard::get(&gdk::SELECTION_CLIPBOARD).clear();
    }
}
