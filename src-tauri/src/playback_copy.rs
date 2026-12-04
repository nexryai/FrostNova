//! Subtitle-free Matroska copies for WebKitGTK. Each viewer owns its job until
//! it closes, including after ffmpeg exits, so seeks can reopen the file.
use serde::Serialize;
use std::{
    collections::HashMap,
    fs,
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Child, Command, Stdio},
    sync::Mutex,
};
use tauri::State;
use tempfile::TempDir;

#[derive(Default)]
pub struct Copies(Mutex<HashMap<String, CopyJob>>);

struct CopyJob {
    directory: TempDir,
    child: Child,
}

impl Drop for CopyJob {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Copies {
    pub fn clear(&self) {
        self.0.lock().unwrap().clear();
    }
}

const OUTPUT: &str = "playback.mkv";

#[tauri::command]
pub async fn start_playback_copy(
    path: String,
    copies: State<'_, Copies>,
) -> Result<String, String> {
    let job = crate::blocking(move || {
        let input = Path::new(&path);
        if !input.is_absolute()
            || !input
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("mkv"))
            || !input.is_file()
        {
            return Err("Expected a local MKV file.".into());
        }
        let cache = dirs::cache_dir()
            .ok_or("Cache directory unavailable")?
            .join("FrostNova");
        fs::create_dir_all(&cache).map_err(|e| e.to_string())?;
        let stats = rustix::fs::statvfs(&cache).map_err(|e| e.to_string())?;
        if stats.f_bavail.saturating_mul(stats.f_frsize)
            < input.metadata().map_err(|e| e.to_string())?.len()
        {
            return Err(format!(
                "Not enough free space in {} for a playback copy.",
                cache.display()
            ));
        }
        let directory = tempfile::Builder::new()
            .prefix("playback-")
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir_in(cache)
            .map_err(|e| e.to_string())?;
        let child = Command::new("/usr/bin/ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-n",
                "-protocol_whitelist",
                "file",
                "-f",
                "matroska",
                "-i",
            ])
            .arg(input)
            // Capital V excludes attached cover images, but retains the film.
            .args([
                "-map",
                "0:V:0",
                "-map",
                "0:a?",
                "-map_chapters",
                "0",
                "-c",
                "copy",
            ])
            .arg(directory.path().join(OUTPUT))
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Could not start /usr/bin/ffmpeg: {e}"))?;
        Ok(CopyJob { directory, child })
    })
    .await?;
    let id = job
        .directory
        .path()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    copies.0.lock().unwrap().insert(id.clone(), job);
    Ok(id)
}

#[derive(Serialize)]
pub struct CopyStatus {
    bytes: u64,
    path: Option<String>,
}

#[tauri::command]
pub fn playback_copy_status(id: String, copies: State<'_, Copies>) -> Result<CopyStatus, String> {
    let mut copies = copies.0.lock().unwrap();
    let job = copies.get_mut(&id).ok_or("Playback copy was closed")?;
    let output = job.directory.path().join(OUTPUT);
    let status = job.child.try_wait().map_err(|e| e.to_string())?;
    if status.is_some_and(|status| !status.success()) {
        copies.remove(&id);
        return Err("FFmpeg could not create the subtitle-free playback copy.".into());
    }
    Ok(CopyStatus {
        bytes: output.metadata().map(|meta| meta.len()).unwrap_or_default(),
        path: status.map(|_| output.to_string_lossy().into_owned()),
    })
}

#[tauri::command]
pub fn close_playback_copy(id: String, copies: State<'_, Copies>) {
    copies.0.lock().unwrap().remove(&id);
}
