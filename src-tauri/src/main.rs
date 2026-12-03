mod archive;
mod archive_name;
mod files;
mod launcher;
mod sandbox;
mod settings;
mod transfer;
mod unpack;

use std::{path::PathBuf, process::ExitCode};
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

fn main() -> ExitCode {
    // Fork the helper while the process still has a single thread.
    let launcher = match launcher::Launcher::spawn() {
        Ok(launcher) => launcher,
        Err(error) => {
            eprintln!("FrostNova could not start its launcher: {error}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(error) = sandbox::deny_network() {
        eprintln!("FrostNova requires Landlock ABI 4 to block network access: {error}");
        return ExitCode::FAILURE;
    }

    let requested = std::env::args_os().nth(1).map(PathBuf::from);
    tauri::Builder::default()
        .manage(files::Launch::new(requested))
        .manage(launcher)
        .invoke_handler(tauri::generate_handler![
            allow_photo,
            files::launch,
            files::places,
            files::list_directory,
            files::resolve_location,
            files::create_folder,
            files::rename_entry,
            files::trash_entry,
            files::transfer_entries,
            files::extract_archive,
            files::open_external,
            settings::load_settings,
            settings::save_settings,
        ])
        .setup(|app| {
            let window =
                WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                    .title("FrostNova")
                    .inner_size(1000.0, 650.0)
                    .min_inner_size(480.0, 320.0)
                    .decorations(false)
                    .transparent(true)
                    .on_navigation(allowed)
                    .build()?;
            window.with_webview(allow_local_media)?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("FrostNova failed to start");
    ExitCode::SUCCESS
}
