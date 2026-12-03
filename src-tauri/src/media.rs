//! Media decoding through the sandboxed decoder.
//!
//! The webview never receives encoded media. Photos arrive as bounded RGBA
//! buffers, video as fixed-size RGBA frames, and audio as raw PCM, which the
//! interface draws and schedules without a codec.

use crate::{blocking, decode, files};
use frostnova_common::protocol::{
    AUDIO_CHANNELS, AUDIO_RATE, MAX_IMAGE_SIDE, MAX_RATE, MAX_START, MIN_RATE, VIDEO_FPS, fit_video,
};
use serde::Serialize;
use std::{
    collections::HashMap,
    io::{self, Read},
    path::{Path, PathBuf},
    process::Child,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc::{Receiver, RecvTimeoutError, sync_channel},
    },
    time::Duration,
};
use tauri::ipc::Response;

/// Decodes a photo and returns its width, height and RGBA pixels.
#[tauri::command]
pub async fn read_photo(path: String) -> Result<Response, String> {
    blocking(move || {
        let mut child = decode::child(Path::new(&path), "image")
            .and_then(|mut command| command.spawn())
            .map_err(|error| error.to_string())?;
        let stderr = decode::error_reader(child.stderr.take().unwrap(), 4096);
        let mut output = child.stdout.take().unwrap();
        let result = read_rgba(&mut output);
        drop(output);
        let _ = child.kill();
        let _ = child.wait();
        let error = stderr.join().unwrap_or_default();
        match result {
            Ok(image) => Ok(Response::new(image)),
            Err(_) if !error.is_empty() => Err(error),
            Err(error) => Err(error.to_string()),
        }
    })
    .await
}

fn read_rgba(input: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut header = [0; 8];
    input.read_exact(&mut header)?;
    let width = u32::from_le_bytes(header[..4].try_into().unwrap());
    let height = u32::from_le_bytes(header[4..].try_into().unwrap());
    if width == 0 || height == 0 || width > MAX_IMAGE_SIDE || height > MAX_IMAGE_SIDE {
        return Err(io::Error::other("Invalid decoded image size"));
    }
    let length = width as usize * height as usize * 4;
    let mut image = Vec::with_capacity(header.len() + length);
    image.extend_from_slice(&header);
    image.resize(header.len() + length, 0);
    input.read_exact(&mut image[header.len()..])?;
    Ok(image)
}

#[derive(Clone, Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VideoInfo {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}

#[derive(Clone, Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MediaInfo {
    pub id: u64,
    pub duration: Option<f64>,
    pub video: Option<VideoInfo>,
    pub audio: bool,
    pub sample_rate: u32,
    pub channels: u32,
}

#[derive(Debug, PartialEq)]
struct Probe {
    duration: Option<f64>,
    /// The display size of the first video stream, or zero when unknown.
    video: Option<(u32, u32)>,
    audio: bool,
}

/// Reads stream details from FFmpeg's description of its input.
fn parse_probe(text: &str) -> Option<Probe> {
    if !text.lines().any(|line| line.starts_with("Input #0")) {
        return None;
    }
    let mut duration = None;
    let mut video = None;
    let mut audio = false;
    let mut in_video = false;
    for line in text.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("Duration: ") {
            let value = rest.split(',').next().unwrap_or_default();
            let parts: Vec<f64> = value
                .split(':')
                .map_while(|part| part.parse().ok())
                .collect();
            if let [hours, minutes, seconds] = parts[..] {
                duration = Some(hours * 3600.0 + minutes * 60.0 + seconds);
            }
        } else if line.starts_with("Stream #") {
            in_video = false;
            if line.contains(": Audio: ") {
                audio = true;
            } else if line.contains(": Video: ")
                && !line.contains("(attached pic)")
                && video.is_none()
            {
                in_video = true;
                video = line
                    .split([',', ' '])
                    .filter_map(|token| token.split_once('x'))
                    .find_map(|(width, height)| {
                        let width: u32 = width.parse().ok()?;
                        let height: u32 = height.parse().ok()?;
                        (width > 0 && height > 0).then_some((width, height))
                    })
                    .or(Some((0, 0)));
            }
        } else if in_video && let Some(rest) = line.split("rotation of ").nth(1) {
            let degrees: f64 = rest
                .split_whitespace()
                .next()
                .and_then(|value| value.parse().ok())
                .unwrap_or_default();
            if (degrees.abs() - 90.0).abs() < 1.0 || (degrees.abs() - 270.0).abs() < 1.0 {
                video = video.map(|(width, height)| (height, width));
            }
        }
    }
    Some(Probe {
        duration: duration.filter(|value| *value > 0.0),
        video,
        audio,
    })
}

enum Chunk {
    Data(Vec<u8>),
    End(Option<String>),
}

struct Stream {
    receiver: Receiver<Chunk>,
    /// An end marker that arrived after data which was already returned.
    end: Option<Option<String>>,
}

struct Session {
    path: PathBuf,
    info: MediaInfo,
    generation: u64,
    processes: Vec<Child>,
    video: Option<Arc<Mutex<Stream>>>,
    audio: Option<Arc<Mutex<Stream>>>,
}

impl Session {
    fn stop(&mut self) {
        self.video = None;
        self.audio = None;
        for process in &mut self.processes {
            let _ = process.kill();
            let _ = process.wait();
        }
        self.processes.clear();
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop();
    }
}

#[derive(Default)]
pub struct Sessions {
    next: AtomicU64,
    map: Mutex<HashMap<u64, Session>>,
}

impl Sessions {
    pub fn close_all(&self) {
        self.map.lock().unwrap().clear();
    }
}

const AUDIO_CHUNK: usize = (AUDIO_RATE / 10 * AUDIO_CHANNELS * 2) as usize;

fn spawn_stream(
    path: &Path,
    args: &[String],
    chunk: usize,
    depth: usize,
    partial: bool,
) -> io::Result<(Child, Stream)> {
    let mut child = decode::child(path, args[0].as_str())?
        .args(&args[1..])
        .spawn()?;
    let mut output = child.stdout.take().unwrap();
    let stderr = decode::error_reader(child.stderr.take().unwrap(), 4096);
    let (sender, receiver) = sync_channel(depth);
    std::thread::spawn(move || {
        loop {
            let mut data = vec![0; chunk];
            let mut filled = 0;
            while filled < chunk {
                match output.read(&mut data[filled..]) {
                    Ok(0) => break,
                    Ok(read) => filled += read,
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
            if filled == chunk || (partial && filled > 0) {
                data.truncate(filled);
                if sender.send(Chunk::Data(data)).is_err() {
                    return;
                }
            }
            if filled < chunk {
                break;
            }
        }
        drop(output);
        let error = stderr.join().unwrap_or_default();
        let _ = sender.send(Chunk::End((!error.is_empty()).then_some(error)));
    });
    Ok((
        child,
        Stream {
            receiver,
            end: None,
        },
    ))
}

#[tauri::command]
pub async fn media_open(
    sessions: tauri::State<'_, Sessions>,
    path: String,
) -> Result<MediaInfo, String> {
    let kind = files::kind(Path::new(&path));
    if !matches!(kind, Some(files::Kind::Audio | files::Kind::Video)) {
        return Err("This file is not audio or video".to_owned());
    }
    let probe_path = PathBuf::from(&path);
    let Probe {
        duration,
        video,
        audio,
    } = blocking(move || {
        let output = decode::child(&probe_path, "probe")
            .and_then(|mut command| command.output())
            .map_err(|error| error.to_string())?;
        let text = String::from_utf8_lossy(&output.stderr[..output.stderr.len().min(65536)]);
        parse_probe(&text).ok_or_else(|| {
            text.lines()
                .rev()
                .find(|line| !line.trim().is_empty())
                .unwrap_or("The decoder could not read this file")
                .trim()
                .to_owned()
        })
    })
    .await?;
    let video = video
        .filter(|_| kind == Some(files::Kind::Video))
        .map(|(width, height)| {
            let (width, height) = fit_video(width, height);
            VideoInfo {
                width,
                height,
                fps: VIDEO_FPS,
            }
        });
    if video.is_none() && !audio {
        return Err("This file has no playable stream".to_owned());
    }
    let id = sessions.next.fetch_add(1, Ordering::Relaxed) + 1;
    let info = MediaInfo {
        id,
        duration,
        video,
        audio,
        sample_rate: AUDIO_RATE,
        channels: AUDIO_CHANNELS,
    };
    sessions.map.lock().unwrap().insert(
        id,
        Session {
            path: PathBuf::from(path),
            info: info.clone(),
            generation: 0,
            processes: Vec::new(),
            video: None,
            audio: None,
        },
    );
    Ok(info)
}

/// Restarts decoding at `start` seconds and returns the new stream generation.
#[tauri::command]
pub async fn media_start(
    sessions: tauri::State<'_, Sessions>,
    id: u64,
    start: f64,
    rate: f64,
) -> Result<u64, String> {
    if !(0.0..=MAX_START).contains(&start) || !(MIN_RATE..=MAX_RATE).contains(&rate) {
        return Err("Invalid playback position or rate".to_owned());
    }
    let (path, info) = {
        let mut map = sessions.map.lock().unwrap();
        let session = map.get_mut(&id).ok_or("This media session has closed")?;
        session.stop();
        (session.path.clone(), session.info.clone())
    };
    let streams = blocking(move || {
        let mut processes = Vec::new();
        let start = format!("{start:.3}");
        let video = match &info.video {
            Some(video) => {
                let args = [
                    "video".to_owned(),
                    start.clone(),
                    video.width.to_string(),
                    video.height.to_string(),
                ];
                let frame = video.width as usize * video.height as usize * 4;
                let (child, stream) =
                    spawn_stream(&path, &args, frame, 4, false).map_err(|e| e.to_string())?;
                processes.push(child);
                Some(stream)
            }
            None => None,
        };
        let audio = if info.audio {
            let args = ["audio".to_owned(), start, format!("{rate:.3}")];
            match spawn_stream(&path, &args, AUDIO_CHUNK, 8, true) {
                Ok((child, stream)) => {
                    processes.push(child);
                    Some(stream)
                }
                Err(error) => {
                    for process in &mut processes {
                        let _ = process.kill();
                        let _ = process.wait();
                    }
                    return Err(error.to_string());
                }
            }
        } else {
            None
        };
        Ok((processes, video, audio))
    })
    .await?;
    let mut map = sessions.map.lock().unwrap();
    let Some(session) = map.get_mut(&id) else {
        // Dropping the processes here would leave zombies, so reap them.
        let (mut processes, _, _) = streams;
        for process in &mut processes {
            let _ = process.kill();
            let _ = process.wait();
        }
        return Err("This media session has closed".to_owned());
    };
    session.stop();
    let (processes, video, audio) = streams;
    session.generation += 1;
    session.processes = processes;
    session.video = video.map(|stream| Arc::new(Mutex::new(stream)));
    session.audio = audio.map(|stream| Arc::new(Mutex::new(stream)));
    Ok(session.generation)
}

/// Returns the next decoded data of a stream.
///
/// The response is empty when the stream has ended. Decoder failures are
/// returned as errors after the data that preceded them.
#[tauri::command]
pub async fn media_read(
    sessions: tauri::State<'_, Sessions>,
    id: u64,
    generation: u64,
    stream: String,
) -> Result<Response, String> {
    let (stream, batch) = {
        let map = sessions.map.lock().unwrap();
        let session = map.get(&id).ok_or("This media session has closed")?;
        if session.generation != generation {
            return Err("stale".to_owned());
        }
        match stream.as_str() {
            "video" => (session.video.clone(), 2),
            "audio" => (session.audio.clone(), 4),
            _ => return Err("Unknown stream".to_owned()),
        }
    };
    let Some(stream) = stream else {
        return Ok(Response::new(Vec::new()));
    };
    blocking(move || {
        let mut stream = stream.lock().unwrap();
        if let Some(end) = stream.end.clone() {
            return end.map_or_else(|| Ok(Response::new(Vec::new())), Err);
        }
        let mut data = Vec::new();
        let mut chunks = 0;
        while chunks < batch {
            let chunk = if chunks == 0 {
                // Wake periodically so a closed session cannot pin a thread.
                match stream.receiver.recv_timeout(Duration::from_secs(5)) {
                    Ok(chunk) => chunk,
                    Err(RecvTimeoutError::Timeout) => return Err("pending".to_owned()),
                    Err(RecvTimeoutError::Disconnected) => Chunk::End(None),
                }
            } else {
                match stream.receiver.try_recv() {
                    Ok(chunk) => chunk,
                    Err(_) => break,
                }
            };
            match chunk {
                Chunk::Data(chunk) => {
                    data.extend_from_slice(&chunk);
                    chunks += 1;
                }
                Chunk::End(error) => {
                    stream.end = Some(error.clone());
                    if data.is_empty() {
                        return error.map_or_else(|| Ok(Response::new(Vec::new())), Err);
                    }
                    break;
                }
            }
        }
        Ok(Response::new(data))
    })
    .await
}

#[tauri::command]
pub async fn media_close(sessions: tauri::State<'_, Sessions>, id: u64) -> Result<(), String> {
    let session = sessions.map.lock().unwrap().remove(&id);
    // Killing and reaping the decoders can block briefly.
    blocking(move || {
        drop(session);
        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "Input #0, mov,mp4,m4a,3gp,3g2,mj2, from 'fd:':
  Metadata:
    major_brand     : isom
  Duration: 00:01:02.50, start: 0.000000, bitrate: 1205 kb/s
  Stream #0:0[0x1](und): Video: h264 (High) (avc1 / 0x31637661), yuv420p(progressive), 1920x1080 [SAR 1:1 DAR 16:9], 1071 kb/s, 30 fps, 30 tbr, 15360 tbn (default)
      Side data:
        displaymatrix: rotation of -90.00 degrees
  Stream #0:1[0x2](und): Audio: aac (LC) (mp4a / 0x6134706D), 48000 Hz, stereo, fltp, 128 kb/s (default)
At least one output file must be specified";

    #[test]
    fn parses_ffmpeg_input_description() {
        assert_eq!(
            parse_probe(SAMPLE),
            Some(Probe {
                duration: Some(62.5),
                video: Some((1080, 1920)),
                audio: true,
            })
        );
        let audio = "Input #0, mp3, from 'fd:':
  Duration: N/A, start: 0.025057, bitrate: N/A
  Stream #0:0: Audio: mp3 (mp3float), 44100 Hz, stereo, fltp, 320 kb/s
  Stream #0:1: Video: mjpeg (Baseline), yuvj420p(pc), 500x500 [SAR 1:1 DAR 1:1], 90k tbr (attached pic)";
        assert_eq!(
            parse_probe(audio),
            Some(Probe {
                duration: None,
                video: None,
                audio: true,
            })
        );
        assert_eq!(parse_probe("Decoder: Landlock is unavailable"), None);
    }

    #[test]
    fn reads_bounded_rgba() {
        let mut data = Vec::new();
        data.extend_from_slice(&2u32.to_le_bytes());
        data.extend_from_slice(&1u32.to_le_bytes());
        data.extend_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(read_rgba(&mut data.as_slice()).unwrap().len(), 16);
        let mut huge = Vec::new();
        huge.extend_from_slice(&(MAX_IMAGE_SIDE + 1).to_le_bytes());
        huge.extend_from_slice(&1u32.to_le_bytes());
        assert!(read_rgba(&mut huge.as_slice()).is_err());
    }
}
