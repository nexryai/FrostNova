use crate::blocking;
use serde::Serialize;
use std::{
    ffi::{CStr, CString, c_char, c_int},
    fs,
    os::unix::{
        ffi::OsStrExt,
        fs::{MetadataExt, PermissionsExt},
    },
    path::{Path, PathBuf},
    process::Command,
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

#[derive(Serialize)]
struct Media {
    duration: Option<f64>,
    format: Option<String>,
    streams: Vec<Stream>,
}

#[derive(Serialize)]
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

/// `FnMediaStream`: one stream from `native/media/probe.cpp`.
#[repr(C)]
#[derive(Default)]
struct FnMediaStream {
    index: u32,
    codec_type: *mut c_char,
    codec_name: *mut c_char,
    codec_long_name: *mut c_char,
    profile: *mut c_char,
    bit_rate: *mut c_char,
    width: u32,
    height: u32,
    sample_rate: *mut c_char,
    channels: u32,
    channel_layout: *mut c_char,
    pix_fmt: *mut c_char,
}

/// `FnMedia`: the container and stream metadata, owned by the caller after a
/// successful probe.
#[repr(C)]
#[derive(Default)]
struct FnMedia {
    duration: f64,
    has_duration: c_int,
    format: *mut c_char,
    stream_count: u32,
    streams: *mut FnMediaStream,
}

unsafe extern "C" {
    fn fn_media_probe(path: *const c_char, formats: *const c_char, media: *mut FnMedia) -> c_int;
    fn fn_media_free(media: *mut FnMedia);
}

unsafe fn text(value: *mut c_char) -> Option<String> {
    if value.is_null() {
        None
    } else {
        Some(
            unsafe { CStr::from_ptr(value) }
                .to_string_lossy()
                .into_owned(),
        )
    }
}

unsafe fn media_from_raw(raw: &FnMedia) -> Media {
    let streams = if raw.streams.is_null() || raw.stream_count == 0 {
        Vec::new()
    } else {
        unsafe { std::slice::from_raw_parts(raw.streams, raw.stream_count as usize) }
            .iter()
            .map(|stream| Stream {
                index: stream.index,
                codec_type: unsafe { text(stream.codec_type) },
                codec_name: unsafe { text(stream.codec_name) },
                codec_long_name: unsafe { text(stream.codec_long_name) },
                profile: unsafe { text(stream.profile) },
                bit_rate: unsafe { text(stream.bit_rate) },
                width: (stream.width > 0).then_some(stream.width),
                height: (stream.height > 0).then_some(stream.height),
                sample_rate: unsafe { text(stream.sample_rate) },
                channels: (stream.channels > 0).then_some(stream.channels),
                channel_layout: unsafe { text(stream.channel_layout) },
                pix_fmt: unsafe { text(stream.pix_fmt) },
            })
            .collect()
    };
    let duration = (raw.has_duration != 0)
        .then_some(raw.duration)
        .filter(|value| value.is_finite() && *value >= 0.0);
    Media {
        duration,
        format: unsafe { text(raw.format) },
        streams,
    }
}

fn media(path: &Path) -> Result<Media, String> {
    let path = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| "The media path contains an invalid character".to_owned())?;
    let formats = CString::new(MEDIA_FORMATS).map_err(|error| error.to_string())?;
    let mut raw = FnMedia::default();
    let result = unsafe { fn_media_probe(path.as_ptr(), formats.as_ptr(), &raw mut raw) };
    if result != 0 {
        unsafe { fn_media_free(&raw mut raw) };
        return Err("Media information is unavailable for this file.".to_owned());
    }
    let media = unsafe { media_from_raw(&raw) };
    unsafe { fn_media_free(&raw mut raw) };
    Ok(media)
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

#[cfg(test)]
mod tests {
    use super::{FnMedia, FnMediaStream};
    use std::mem::{align_of, offset_of, size_of};

    #[test]
    fn probes_a_wav_file() {
        use std::io::Write;

        let samples = vec![128_u8; 8000];
        let mut wav = Vec::with_capacity(44 + samples.len());
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36_u32 + samples.len() as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16_u32.to_le_bytes());
        wav.extend_from_slice(&1_u16.to_le_bytes());
        wav.extend_from_slice(&1_u16.to_le_bytes());
        wav.extend_from_slice(&8000_u32.to_le_bytes());
        wav.extend_from_slice(&8000_u32.to_le_bytes());
        wav.extend_from_slice(&1_u16.to_le_bytes());
        wav.extend_from_slice(&8_u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(samples.len() as u32).to_le_bytes());
        wav.extend_from_slice(&samples);
        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.write_all(&wav).unwrap();
        file.flush().unwrap();
        let media = super::media(file.path()).unwrap();
        assert!(
            media
                .duration
                .is_some_and(|seconds| (seconds - 1.0).abs() < 0.1)
        );
        assert!(
            media
                .format
                .as_deref()
                .is_some_and(|name| name.contains("WAV"))
        );
        assert_eq!(media.streams.len(), 1);
        let stream = &media.streams[0];
        assert_eq!(stream.codec_name.as_deref(), Some("pcm_u8"));
        assert_eq!(stream.sample_rate.as_deref(), Some("8000"));
        assert_eq!(stream.channels, Some(1));
    }

    /// The layouts must match `FnMediaStream` and `FnMedia` in
    /// `native/include/frostnova/media/probe.hpp`.
    #[test]
    fn ffi_layouts_match_the_header() {
        assert_eq!(
            (size_of::<FnMediaStream>(), align_of::<FnMediaStream>()),
            (88, 8)
        );
        assert_eq!(offset_of!(FnMediaStream, codec_type), 8);
        assert_eq!(offset_of!(FnMediaStream, width), 48);
        assert_eq!(offset_of!(FnMediaStream, sample_rate), 56);
        assert_eq!(offset_of!(FnMediaStream, channels), 64);
        assert_eq!(offset_of!(FnMediaStream, channel_layout), 72);
        assert_eq!(offset_of!(FnMediaStream, pix_fmt), 80);
        assert_eq!((size_of::<FnMedia>(), align_of::<FnMedia>()), (40, 8));
        assert_eq!(offset_of!(FnMedia, format), 16);
        assert_eq!(offset_of!(FnMedia, stream_count), 24);
        assert_eq!(offset_of!(FnMedia, streams), 32);
    }
}
