//! Media playback through libmpv, drawn under the webview by the C++ surface in
//! `native/player/surface.cpp`, whose C ABI `native/include/frostnova/player/surface.hpp`
//! declares.
//!
//! Only local media paths and typed playback controls cross the IPC boundary.
//! The GTK thread renders, so it must never call the blocking mpv client API:
//! mpv's core can wait for that thread to draw a frame. This module owns each
//! mpv handle and uses it only from worker threads; the GTK thread creates and
//! frees the render context and records the layout for the ambient light.
use crate::files::{Kind, kind};
use glib::object::ObjectType;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    ffi::{CStr, CString, c_char, c_int, c_void},
    path::Path,
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicI32, AtomicPtr, Ordering},
    },
};

type Ptr = *mut c_void;

/// `FnMargins`: the video box as fractions of the window.
#[repr(C)]
#[derive(Clone, Copy)]
struct Margins {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

/// `FnVideoSize`.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct VideoSize {
    width: i64,
    height: i64,
}

/// `FnEvents`: what a handle reported since it opened.
#[repr(C)]
#[derive(Default)]
struct Events {
    loaded: c_int,
    error: c_int,
    size: VideoSize,
}

unsafe extern "C" {
    fn fn_player_attach(view: Ptr);
    fn fn_player_dispatch(run: extern "C" fn(Ptr), data: Ptr);
    fn fn_player_open(view: Ptr, path: *const c_char, video: c_int, error: *mut c_int) -> Ptr;
    fn fn_player_detach(view: Ptr);
    fn fn_player_viewport(view: Ptr, margins: Margins);
    fn fn_player_video_size(view: Ptr, size: VideoSize);
    fn fn_player_compact(view: Ptr, enable: c_int);
    fn fn_player_display(view: Ptr, display: c_int);
    fn fn_player_fullscreen() -> bool;
    fn fn_player_drain(mpv: Ptr, events: *mut Events);
    fn mpv_get_property_string(handle: Ptr, name: *const c_char) -> *mut c_char;
    fn mpv_set_property_string(handle: Ptr, name: *const c_char, value: *const c_char) -> c_int;
    fn mpv_command(handle: Ptr, args: *const *const c_char) -> c_int;
    fn mpv_error_string(code: c_int) -> *const c_char;
    fn mpv_free(data: Ptr);
    fn mpv_terminate_destroy(handle: Ptr);
}

/// The WebKitWebView of the main window; used only on the GTK thread.
static VIEW: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

pub fn attach(webview: tauri::webview::PlatformWebview) {
    let view: Ptr = webview.inner().as_ptr().cast();
    unsafe { fn_player_attach(view) };
    VIEW.store(view, Ordering::Release);
}

/// An mpv handle, destroyed when the last user drops it.
struct Session {
    mpv: Ptr,
    events: Mutex<Events>,
}

// The mpv client API is thread-safe; the handle is freed only in `drop`.
unsafe impl Send for Session {}
unsafe impl Sync for Session {}

impl Drop for Session {
    fn drop(&mut self) {
        // The GTK thread has already freed the render context.
        unsafe { mpv_terminate_destroy(self.mpv) };
    }
}

static SESSIONS: LazyLock<Mutex<HashMap<i32, Arc<Session>>>> = LazyLock::new(Default::default);
static NEXT_ID: AtomicI32 = AtomicI32::new(1);

fn session(id: i32) -> Result<Arc<Session>, String> {
    SESSIONS
        .lock()
        .unwrap()
        .get(&id)
        .cloned()
        .ok_or_else(|| "Player closed".to_owned())
}

/// Destroys mpv handles away from the GTK thread; shutting down can block.
fn retire(sessions: Vec<Arc<Session>>) {
    if !sessions.is_empty() {
        tauri::async_runtime::spawn_blocking(move || drop(sessions));
    }
}

type Job = Box<dyn FnOnce(Ptr) + Send>;

extern "C" fn run_job(data: Ptr) {
    let job = unsafe { Box::from_raw(data.cast::<Job>()) };
    job(VIEW.load(Ordering::Acquire));
}

/// Runs work on the GTK thread. Tauri's `with_webview` waits behind video
/// redraws, so this goes through GLib at a higher priority.
async fn on_ui<T: Send + 'static>(
    work: impl FnOnce(Ptr) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let (send, recv) = tokio::sync::oneshot::channel();
    let job: Job = Box::new(move |view| {
        let result = if view.is_null() {
            Err("The player is not ready".to_owned())
        } else {
            work(view)
        };
        let _ = send.send(result);
    });
    unsafe { fn_player_dispatch(run_job, Box::into_raw(Box::new(job)).cast()) };
    recv.await.map_err(|_| "Player window closed".to_string())?
}

async fn on_worker<T: Send + 'static>(
    session: Arc<Session>,
    work: impl FnOnce(&Session) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    crate::blocking(move || work(&session)).await
}

fn checked(code: i32) -> Result<i32, String> {
    if code >= 0 {
        Ok(code)
    } else {
        Err(format!(
            "mpv: {}",
            unsafe { CStr::from_ptr(mpv_error_string(code)) }.to_string_lossy()
        ))
    }
}

#[tauri::command]
pub async fn player_open(path: String) -> Result<i32, String> {
    let file = Path::new(&path);
    let kind = kind(file);
    if !file.is_absolute() || !matches!(kind, Some(Kind::Video | Kind::Audio)) || !file.is_file() {
        return Err("Expected a local audio or video file".into());
    }
    let path = CString::new(path).map_err(|e| e.to_string())?;
    // One player at a time; opening frees the previous render context first.
    let previous: Vec<_> = SESSIONS.lock().unwrap().drain().map(|(_, s)| s).collect();
    let opened = on_ui(move |view| {
        let mut error = 0;
        let video = (kind == Some(Kind::Video)).into();
        let mpv = unsafe { fn_player_open(view, path.as_ptr(), video, &mut error) };
        if mpv.is_null() {
            checked(error)?;
            return Err("mpv could not start".into());
        }
        Ok(Arc::new(Session {
            mpv,
            events: Mutex::default(),
        }))
    })
    .await;
    retire(previous);
    let session = opened?;
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    SESSIONS.lock().unwrap().insert(id, session);
    Ok(id)
}

#[tauri::command]
pub async fn player_close(id: i32) -> Result<(), String> {
    let Some(session) = SESSIONS.lock().unwrap().remove(&id) else {
        return Ok(());
    };
    let result = on_ui(|view| {
        unsafe { fn_player_detach(view) };
        Ok(())
    })
    .await;
    retire(vec![session]);
    result
}

fn property(mpv: Ptr, name: &str) -> String {
    let name = CString::new(name).unwrap();
    let value = unsafe { mpv_get_property_string(mpv, name.as_ptr()) };
    if value.is_null() {
        return String::new();
    }
    let text = unsafe { CStr::from_ptr(value) }
        .to_string_lossy()
        .into_owned();
    unsafe { mpv_free(value.cast()) };
    text
}

fn number(mpv: Ptr, name: &str) -> f64 {
    property(mpv, name)
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .unwrap_or_default()
}

fn set(mpv: Ptr, name: &str, value: &str) -> Result<(), String> {
    let name = CString::new(name).map_err(|e| e.to_string())?;
    let value = CString::new(value).map_err(|e| e.to_string())?;
    checked(unsafe { mpv_set_property_string(mpv, name.as_ptr(), value.as_ptr()) }).map(drop)
}

#[derive(Serialize)]
pub struct Track {
    id: i64,
    name: String,
}
#[derive(Serialize)]
pub struct Chapter {
    start: f64,
    title: String,
}
#[derive(Serialize)]
pub struct Details {
    tracks: Vec<Track>,
    chapters: Vec<Chapter>,
}

fn details(mpv: Ptr) -> Details {
    let mut tracks = Vec::new();
    for i in 0..number(mpv, "track-list/count") as usize {
        let key = format!("track-list/{i}");
        if property(mpv, &format!("{key}/type")) != "audio" {
            continue;
        }
        let id = number(mpv, &format!("{key}/id")) as i64;
        let name = ["title", "lang", "codec"]
            .map(|field| property(mpv, &format!("{key}/{field}")))
            .into_iter()
            .filter(|v| !v.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        tracks.push(Track { id, name });
    }
    let chapters = (0..number(mpv, "chapter-list/count") as usize)
        .map(|i| Chapter {
            start: number(mpv, &format!("chapter-list/{i}/time")),
            title: property(mpv, &format!("chapter-list/{i}/title")),
        })
        .collect();
    Details { tracks, chapters }
}

#[derive(Serialize)]
pub struct Status {
    time: f64,
    duration: f64,
    paused: bool,
    ended: bool,
    volume: f64,
    muted: bool,
    speed: f64,
    aid: i64,
    /// Whether the window is fullscreen, which the compositor can also change.
    fullscreen: bool,
    details: Option<Details>,
}

#[tauri::command]
pub async fn player_status(id: i32, metadata: bool) -> Result<Status, String> {
    let (status, size) = on_worker(session(id)?, move |session| {
        let mpv = session.mpv;
        let mut events = session.events.lock().unwrap();
        let size = events.size;
        unsafe { fn_player_drain(mpv, &mut *events) };
        checked(events.error)?;
        let loaded = events.loaded != 0;
        let resized = (size != events.size).then_some(events.size);
        drop(events);
        let status = Status {
            time: number(mpv, "time-pos"),
            duration: number(mpv, "duration"),
            paused: !loaded || property(mpv, "pause") == "yes",
            ended: property(mpv, "eof-reached") == "yes",
            volume: number(mpv, "volume"),
            muted: property(mpv, "mute") == "yes",
            speed: number(mpv, "speed"),
            aid: number(mpv, "aid") as i64,
            fullscreen: unsafe { fn_player_fullscreen() },
            details: (loaded && metadata).then(|| details(mpv)),
        };
        Ok((status, resized))
    })
    .await?;
    if let Some(size) = size {
        on_ui(move |view| {
            unsafe { fn_player_video_size(view, size) };
            Ok(())
        })
        .await?;
    }
    Ok(status)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", tag = "type", content = "value")]
pub enum Control {
    Pause(bool),
    Seek(f64),
    Mute(bool),
    Volume(f64),
    Speed(f64),
    Audio(i64),
    Compact(bool),
    /// 0 is the normal window, 1 theater mode, and 2 fullscreen video.
    Display(u8),
    /// Margins of the video box as window fractions: left, top, right, bottom.
    Viewport([f64; 4]),
}

fn valid_viewport(margins: [f64; 4]) -> bool {
    let [left, top, right, bottom] = margins;
    margins.iter().all(|v| (0.0..1.0).contains(v)) && left + right < 1.0 && top + bottom < 1.0
}

fn yes_no(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}

#[tauri::command]
pub async fn player_control(id: i32, control: Control) -> Result<(), String> {
    let session = session(id)?;
    match control {
        Control::Compact(enable) => {
            on_ui(move |view| {
                unsafe { fn_player_compact(view, enable.into()) };
                Ok(())
            })
            .await
        }
        Control::Display(display) if display <= 2 => {
            on_ui(move |view| {
                unsafe { fn_player_display(view, display.into()) };
                Ok(())
            })
            .await
        }
        Control::Viewport(margins) if valid_viewport(margins) => {
            on_ui(move |view| {
                let [left, top, right, bottom] = margins;
                let margins = Margins {
                    left,
                    top,
                    right,
                    bottom,
                };
                unsafe { fn_player_viewport(view, margins) };
                Ok(())
            })
            .await?;
            on_worker(session, move |session| {
                let names = ["left", "top", "right", "bottom"];
                for (name, value) in names.iter().zip(margins) {
                    set(
                        session.mpv,
                        &format!("video-margin-ratio-{name}"),
                        &value.to_string(),
                    )?;
                }
                Ok(())
            })
            .await
        }
        Control::Seek(time) if time.is_finite() => {
            on_worker(session, move |session| {
                let args = [
                    "seek".to_owned(),
                    time.max(0.0).to_string(),
                    "absolute+exact".to_owned(),
                ]
                .map(|s| CString::new(s).unwrap());
                let [a, b, c] = args.each_ref().map(|s| s.as_ptr());
                checked(unsafe { mpv_command(session.mpv, [a, b, c, std::ptr::null()].as_ptr()) })
                    .map(drop)
            })
            .await
        }
        Control::Pause(v) => on_worker(session, move |s| set(s.mpv, "pause", yes_no(v))).await,
        Control::Mute(v) => on_worker(session, move |s| set(s.mpv, "mute", yes_no(v))).await,
        Control::Volume(v) if (0.0..=100.0).contains(&v) => {
            on_worker(session, move |s| set(s.mpv, "volume", &v.to_string())).await
        }
        Control::Speed(v) if (0.25..=4.0).contains(&v) => {
            on_worker(session, move |s| set(s.mpv, "speed", &v.to_string())).await
        }
        Control::Audio(v) if v > 0 => {
            on_worker(session, move |s| set(s.mpv, "aid", &v.to_string())).await
        }
        _ => Err("Invalid playback control".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::{Events, Margins, VideoSize, valid_viewport};
    use std::mem::{align_of, offset_of, size_of};

    /// The layouts must match `FnMargins`, `FnVideoSize` and `FnEvents`.
    #[test]
    fn ffi_layouts_match_the_header() {
        assert_eq!((size_of::<Margins>(), align_of::<Margins>()), (32, 8));
        assert_eq!((size_of::<VideoSize>(), align_of::<VideoSize>()), (16, 8));
        assert_eq!((size_of::<Events>(), align_of::<Events>()), (24, 8));
        assert_eq!(offset_of!(Events, size), 8);
    }

    #[test]
    fn rejects_impossible_viewports() {
        assert!(valid_viewport([0.0, 0.2, 0.0, 0.1]));
        assert!(!valid_viewport([0.6, 0.0, 0.5, 0.0]));
        assert!(!valid_viewport([-0.1, 0.0, 0.0, 0.0]));
        assert!(!valid_viewport([f64::NAN, 0.0, 0.0, 0.0]));
    }
}
