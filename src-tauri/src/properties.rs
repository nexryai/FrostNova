use crate::blocking;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::UNIX_EPOCH,
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Properties {
    mime: String,
    size: u64,
    modified: Option<u64>,
    permissions: String,
    uid: u32,
    gid: u32,
    link: Option<PathBuf>,
    media: Option<Media>,
    media_error: Option<String>,
}

#[derive(Deserialize)]
struct Probe {
    format: Option<Format>,
    streams: Vec<Stream>,
}

#[derive(Deserialize)]
struct Format {
    duration: Option<String>,
    format_long_name: Option<String>,
}

#[derive(Serialize)]
struct Media {
    duration: Option<f64>,
    format: Option<String>,
    streams: Vec<Stream>,
}

#[derive(Deserialize, Serialize)]
struct Stream {
    index: u32,
    codec_type: Option<String>,
    codec_name: Option<String>,
    codec_long_name: Option<String>,
    profile: Option<String>,
    bit_rate: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    sample_rate: Option<String>,
    channels: Option<u32>,
    channel_layout: Option<String>,
    pix_fmt: Option<String>,
}

// Use single-image demuxers; image2 can expand a filename into a sequence.
const MEDIA_FORMATS: &str = concat!(
    "mov,matroska,avi,asf,flv,mpeg,mpegts,mpegvideo,ogg,mp3,wav,flac,aac,aiff,ac3,eac3,ape,amr,wv,caf,dts,",
    "png_pipe,apng,jpeg_pipe,webp_pipe,bmp_pipe,gif,ico,tiff_pipe,jpegxl_pipe"
);

fn probe<T: serde::de::DeserializeOwned>(
    path: &Path,
    formats: &str,
    entries: &str,
) -> Result<T, String> {
    if !Path::new("/usr/bin/ffprobe").is_file() {
        return Err("Install ffprobe to inspect codecs and duration.".to_owned());
    }
    let output = Command::new("/usr/bin/timeout")
        .args([
            "--kill-after=1s",
            "5s",
            "/usr/bin/ffprobe",
            "-v",
            "error",
            "-max_alloc",
            "33554432",
            "-max_streams",
            "128",
            "-protocol_whitelist",
            "file",
            "-format_whitelist",
            formats,
            "-show_entries",
            entries,
            "-of",
            "json",
            "-i",
        ])
        .arg(path)
        .env_clear()
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("Could not run ffprobe: {error}"))?;
    if !output.status.success() {
        return Err("Media information is unavailable for this file.".to_owned());
    }
    serde_json::from_slice(&output.stdout).map_err(|error| error.to_string())
}

#[derive(Serialize)]
pub struct Chapter {
    start: f64,
    title: Option<String>,
}

#[tauri::command]
pub async fn video_chapters(path: String) -> Result<Vec<Chapter>, String> {
    #[derive(Deserialize)]
    struct Chapters {
        chapters: Vec<ProbeChapter>,
    }
    #[derive(Deserialize)]
    struct ProbeChapter {
        start_time: String,
        tags: Option<Tags>,
    }
    #[derive(Deserialize)]
    struct Tags {
        title: Option<String>,
    }
    blocking(move || {
        let path = Path::new(&path);
        if !path.is_absolute()
            || !path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("mkv"))
            || !path.is_file()
        {
            return Err("Expected a local Matroska video".to_owned());
        }
        let result: Chapters = probe(path, "matroska", "chapter=start_time:chapter_tags=title")?;
        Ok(result
            .chapters
            .into_iter()
            .filter_map(|chapter| {
                let start: f64 = chapter.start_time.parse().ok()?;
                (start.is_finite() && start >= 0.0).then(|| Chapter {
                    start,
                    title: chapter.tags.and_then(|tags| tags.title),
                })
            })
            .collect())
    })
    .await
}

fn media(path: &Path) -> Result<Media, String> {
    let probe: Probe = probe(
        path,
        MEDIA_FORMATS,
        concat!(
            "format=duration,format_long_name:stream=index,codec_type,codec_name,codec_long_name,profile,bit_rate,",
            "width,height,sample_rate,channels,channel_layout,pix_fmt"
        ),
    )?;
    let duration = probe
        .format
        .as_ref()
        .and_then(|format| format.duration.as_ref())
        .and_then(|duration| duration.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value >= 0.0);
    Ok(Media {
        duration,
        format: probe.format.and_then(|format| format.format_long_name),
        streams: probe.streams,
    })
}

#[tauri::command]
pub async fn file_properties(path: String) -> Result<Properties, String> {
    blocking(move || {
        let path = Path::new(&path);
        if !path.is_absolute() {
            return Err("Expected an absolute file path".to_owned());
        }
        let metadata = fs::symlink_metadata(path).map_err(|error| error.to_string())?;
        let link = fs::read_link(path).ok();
        let mut mime = crate::apps::mime_type(path);
        let regular = fs::metadata(path).is_ok_and(|target| target.is_file());
        if regular {
            // Use magic bytes when the file utility is installed; keep the suffix fallback.
            if let Ok(output) = Command::new("/usr/bin/file")
                .args(["--brief", "--dereference", "--mime-type", "--"])
                .arg(path)
                .env_clear()
                .output()
                && output.status.success()
            {
                mime = String::from_utf8_lossy(&output.stdout).trim().to_owned();
            }
        }
        let mut properties = Properties {
            mime,
            size: metadata.len(),
            modified: metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .map(|time| time.as_millis() as u64),
            permissions: format!("{:04o}", metadata.permissions().mode() & 0o7777),
            uid: metadata.uid(),
            gid: metadata.gid(),
            link,
            media: None,
            media_error: None,
        };
        if regular
            && (properties.mime.starts_with("audio/")
                || properties.mime.starts_with("video/")
                || properties.mime.starts_with("image/")
                || matches!(
                    crate::files::kind(path),
                    Some(
                        crate::files::Kind::Audio
                            | crate::files::Kind::Video
                            | crate::files::Kind::Photo
                    )
                ))
        {
            match media(path) {
                Ok(info) => properties.media = Some(info),
                Err(error) => properties.media_error = Some(error),
            }
        }
        Ok(properties)
    })
    .await
}
