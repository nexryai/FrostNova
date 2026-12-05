mod apps;
mod archive;
mod archive_name;
mod checksums;
mod clipboard;
mod desktop;
mod files;
mod launcher;
mod network_drives;
mod pdf;
mod player;
mod polkit;
mod progress;
mod properties;
mod sandbox;
mod settings;
mod storage;
mod text;
mod transfer;
mod trash_bin;
mod unpack;

use std::{ffi::c_char, path::PathBuf, process::ExitCode};
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

/// Runs blocking work away from the main thread and the async executor.
pub async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| error.to_string())?
}

/// Keeps the webview on the bundled interface.
fn allowed(url: &tauri::Url) -> bool {
    if cfg!(feature = "custom-protocol") {
        matches!(url.scheme(), "tauri" | "http" | "https")
            && matches!(url.host_str(), Some("localhost" | "tauri.localhost"))
    } else {
        url.scheme() == "http" && url.host_str() == Some("localhost") && url.port() == Some(1420)
    }
}

/// Lets the webview load one photo through the asset protocol.
#[tauri::command]
fn allow_photo(app: tauri::AppHandle, path: String) -> Result<(), String> {
    let path = PathBuf::from(path);
    if files::kind(&path) != Some(files::Kind::Photo) || !path.is_file() {
        return Err("This file cannot be previewed".to_owned());
    }
    app.asset_protocol_scope()
        .allow_file(&path)
        .map_err(|error| error.to_string())
}

/// The Wayland app ID, which compositor rules match.
const APP_ID: &std::ffi::CStr = c"me.nexryai.frostnova";

unsafe extern "C" {
    // GTK 3 sends the program name as the Wayland app ID.
    fn g_set_prgname(name: *const c_char);
}

fn main() -> ExitCode {
    let mut arguments = std::env::args_os().skip(1);
    match arguments
        .next()
        .as_deref()
        .and_then(std::ffi::OsStr::to_str)
    {
        Some(archive::EXTRACT_MODE) => return archive::run_child(arguments),
        Some(storage::MODE) => return storage::run_helper(std::env::args().skip(2).collect()),
        Some(network_drives::MODE) => {
            return network_drives::run_helper(std::env::args().skip(2).collect());
        }
        _ => {}
    }
    if unsafe { libc::geteuid() } == 0 {
        eprintln!("The FrostNova window must not run as root");
        return ExitCode::FAILURE;
    }

    // Fork the helper while the process still has a single thread.
    let (launcher, auth_ui) = match launcher::Launcher::spawn() {
        Ok(launcher) => launcher,
        Err(error) => {
            eprintln!("FrostNova could not start its launcher: {error}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(error) = sandbox::deny_network() {
        eprintln!("FrostNova could not block network access: {error}");
        return ExitCode::FAILURE;
    }

    // GLib copies the name, and GTK has not started yet.
    unsafe { g_set_prgname(APP_ID.as_ptr()) };

    let requested = std::env::args_os().nth(1).map(PathBuf::from);
    tauri::Builder::default()
        .manage(files::Launch::new(requested))
        .manage(launcher)
        .manage(auth_ui)
        .invoke_handler(tauri::generate_handler![
            allow_photo,
            clipboard::copy_files,
            clipboard::clear_file_clipboard,
            polkit::polkit_reply,
            desktop::is_default_file_manager,
            desktop::set_default_file_manager,
            files::launch,
            files::places,
            files::list_directory,
            files::resolve_location,
            files::create_folder,
            files::rename_entry,
            files::delete_entries,
            trash_bin::restore_trash,
            trash_bin::empty_trash,
            files::transfer_entries,
            files::extract_archive,
            files::open_external,
            apps::applications_for,
            apps::open_with,
            apps::open_terminal,
            text::read_text,
            pdf::read_pdf,
            text::write_text,
            settings::load_settings,
            settings::save_settings,
            storage::storage_volumes,
            storage::storage_mount,
            network_drives::network_drives,
            network_drives::add_network_drive,
            network_drives::network_drive_mount,
            properties::file_properties,
            player::player_open,
            player::player_status,
            player::player_control,
            player::player_close,
            checksums::file_checksums,
        ])
        .setup(|app| {
            let window =
                WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                    .title("FrostNova")
                    .inner_size(1000.0, 650.0)
                    .min_inner_size(480.0, 320.0)
                    .decorations(false)
                    .on_navigation(allowed)
                    .build()?;
            window.with_webview(player::attach)?;
            app.state::<polkit::Ui>().start(app.handle().clone());
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("FrostNova failed to start");
    ExitCode::SUCCESS
}
