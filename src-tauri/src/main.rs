mod archive;
mod decode;
mod files;
mod media;
mod settings;
mod transfer;

use std::path::PathBuf;
use tauri::{Manager, RunEvent, WebviewUrl, WebviewWindowBuilder};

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

fn main() {
    let requested = std::env::args_os().nth(1).map(PathBuf::from);
    let app = tauri::Builder::default()
        .manage(files::Launch::new(requested))
        .manage(media::Sessions::default())
        .invoke_handler(tauri::generate_handler![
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
            media::read_photo,
            media::media_open,
            media::media_start,
            media::media_read,
            media::media_close,
            settings::load_settings,
            settings::save_settings,
        ])
        .setup(|app| {
            WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title("FrostNova")
                .inner_size(1000.0, 650.0)
                .min_inner_size(480.0, 320.0)
                .decorations(false)
                .transparent(true)
                .on_navigation(allowed)
                .build()?;
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("FrostNova failed to start");
    app.run(|app, event| {
        if let RunEvent::Exit = event {
            app.state::<media::Sessions>().close_all();
        }
    });
}
