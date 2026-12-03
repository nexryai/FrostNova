use crate::{decode, protocol};
use gtk::{gdk, glib, prelude::*};
use std::{
    cell::RefCell,
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    rc::Rc,
    sync::mpsc::{Receiver, SyncSender, sync_channel},
    time::Duration,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Photo,
    Audio,
    Video,
}

pub fn kind(path: &Path) -> Option<Kind> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "tif" | "tiff" | "ico" => {
            Some(Kind::Photo)
        }
        "mp3" | "flac" | "wav" | "ogg" | "opus" | "m4a" | "aac" => Some(Kind::Audio),
        "mp4" | "mkv" | "webm" | "mov" | "avi" | "ts" | "ogv" => Some(Kind::Video),
        _ => None,
    }
}

struct Frame {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

enum Event {
    Frame(Frame),
    Error(String),
    Finished,
}

#[derive(Default)]
struct Playback {
    processes: Vec<Child>,
    events: Option<Receiver<Event>>,
    playing: bool,
    paused: bool,
    finished: bool,
}

impl Playback {
    fn stop(&mut self) {
        self.events = None;
        for process in &mut self.processes {
            if matches!(process.try_wait(), Ok(None)) {
                let _ = process.kill();
            }
            let _ = process.wait();
        }
        self.processes.clear();
        self.playing = false;
        self.paused = false;
        self.finished = false;
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        self.stop();
    }
}

pub struct View {
    pub root: gtk::Box,
    picture: gtk::Picture,
    icon: gtk::Image,
    status: gtk::Label,
    play: gtk::Button,
    stop_button: gtk::Button,
    path: RefCell<Option<PathBuf>>,
    playback: RefCell<Playback>,
}

impl View {
    pub fn new() -> Rc<Self> {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 12);
        root.add_css_class("preview");
        let picture = gtk::Picture::builder()
            .content_fit(gtk::ContentFit::Contain)
            .can_shrink(true)
            .vexpand(true)
            .build();
        let icon = gtk::Image::from_icon_name("audio-x-generic-symbolic");
        icon.set_pixel_size(96);
        icon.set_vexpand(true);
        let status = gtk::Label::new(None);
        status.set_wrap(true);
        let controls = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        controls.set_halign(gtk::Align::Center);
        let play = gtk::Button::from_icon_name("media-playback-start-symbolic");
        play.set_tooltip_text(Some("Play or pause"));
        let stop_button = gtk::Button::from_icon_name("media-playback-stop-symbolic");
        stop_button.set_tooltip_text(Some("Stop"));
        controls.append(&play);
        controls.append(&stop_button);
        root.append(&picture);
        root.append(&icon);
        root.append(&status);
        root.append(&controls);
        let view = Rc::new(Self {
            root,
            picture,
            icon,
            status,
            play,
            stop_button,
            path: RefCell::new(None),
            playback: RefCell::default(),
        });
        let weak = Rc::downgrade(&view);
        view.play.connect_clicked(move |_| {
            if let Some(view) = weak.upgrade() {
                view.toggle();
            }
        });
        let weak = Rc::downgrade(&view);
        view.stop_button.connect_clicked(move |_| {
            if let Some(view) = weak.upgrade() {
                view.stop();
            }
        });
        let weak = Rc::downgrade(&view);
        glib::timeout_add_local(Duration::from_millis(20), move || {
            let Some(view) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            view.update();
            glib::ControlFlow::Continue
        });
        view
    }

    pub fn show(&self, path: &Path, kind: Kind) {
        self.stop();
        self.path.replace(Some(path.to_owned()));
        self.picture.set_paintable(gdk::Paintable::NONE);
        self.picture.set_visible(kind != Kind::Audio);
        self.icon.set_visible(kind == Kind::Audio);
        self.play.set_visible(kind != Kind::Photo);
        self.stop_button.set_visible(kind != Kind::Photo);
        if kind == Kind::Audio {
            self.status.set_text("Ready to play");
        } else {
            let mode = if kind == Kind::Photo {
                "image"
            } else {
                "poster"
            };
            self.status.set_text("Loading preview…");
            if let Err(error) = attach_frames(&mut self.playback.borrow_mut(), path, mode) {
                self.status.set_text(&error.to_string());
            }
        }
    }

    pub fn stop(&self) {
        self.playback.borrow_mut().stop();
        self.play.set_icon_name("media-playback-start-symbolic");
        self.status.set_text("");
    }

    fn toggle(&self) {
        let path = self.path.borrow();
        let Some(path) = path.as_deref() else { return };
        let mut playback = self.playback.borrow_mut();
        if playback.playing {
            let signal = if playback.paused {
                libc::SIGCONT
            } else {
                libc::SIGSTOP
            };
            for process in &mut playback.processes {
                if matches!(process.try_wait(), Ok(None)) {
                    // Child::try_wait keeps track of reaped children.
                    unsafe { libc::kill(process.id() as libc::pid_t, signal) };
                }
            }
            playback.paused = !playback.paused;
        } else {
            playback.stop();
            let result = if kind(path) == Some(Kind::Video) {
                attach_frames(&mut playback, path, "video").map(|()| {
                    // Silent videos remain playable if PipeWire is unavailable.
                    let _ = attach_audio(&mut playback, path, None);
                })
            } else {
                let (sender, receiver) = sync_channel(2);
                playback.events = Some(receiver);
                attach_audio(&mut playback, path, Some(sender))
            };
            if let Err(error) = result {
                playback.stop();
                self.status.set_text(&error.to_string());
                return;
            }
            playback.playing = true;
        }
        self.status
            .set_text(if playback.paused { "Paused" } else { "" });
        self.play.set_icon_name(if playback.paused {
            "media-playback-start-symbolic"
        } else {
            "media-playback-pause-symbolic"
        });
    }

    fn update(&self) {
        let event = self
            .playback
            .borrow()
            .events
            .as_ref()
            .and_then(|events| events.try_recv().ok());
        match event {
            Some(Event::Frame(frame)) => {
                let bytes = glib::Bytes::from_owned(frame.pixels);
                let texture = gdk::MemoryTexture::new(
                    frame.width as i32,
                    frame.height as i32,
                    gdk::MemoryFormat::R8g8b8a8,
                    &bytes,
                    frame.width as usize * 4,
                );
                self.picture.set_paintable(Some(&texture));
                self.status.set_text("");
            }
            Some(Event::Error(error)) => {
                self.stop();
                self.status.set_text(&error);
            }
            Some(Event::Finished) => self.playback.borrow_mut().finished = true,
            None => {}
        }
        let drained = {
            let mut playback = self.playback.borrow_mut();
            playback.finished
                && playback
                    .processes
                    .iter_mut()
                    .all(|process| !matches!(process.try_wait(), Ok(None)))
        };
        if drained {
            self.stop();
        }
    }
}

fn error_reader(mut stderr: impl Read + Send + 'static) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut kept = Vec::new();
        let _ = (&mut stderr).take(4096).read_to_end(&mut kept);
        let _ = io::copy(&mut stderr, &mut io::sink());
        String::from_utf8_lossy(&kept).trim().to_owned()
    })
}

fn attach_frames(playback: &mut Playback, path: &Path, mode: &str) -> io::Result<()> {
    let mut child = decode::child(path, mode)?.spawn()?;
    let mut output = child.stdout.take().unwrap();
    let stderr = error_reader(child.stderr.take().unwrap());
    playback.processes.push(child);
    let (sender, receiver) = sync_channel(2);
    playback.events = Some(receiver);
    let photo = mode == "image";
    let single = mode != "video";
    std::thread::spawn(move || {
        let mut seen_frame = false;
        while let Ok(frame) = read_frame(&mut output, photo) {
            seen_frame = true;
            if sender.send(Event::Frame(frame)).is_err() {
                return;
            }
            if single {
                break;
            }
        }
        drop(output);
        let error = stderr.join().unwrap_or_default();
        let event = if !error.is_empty() || !seen_frame {
            Event::Error(if error.is_empty() {
                "No preview is available".to_owned()
            } else {
                error
            })
        } else {
            Event::Finished
        };
        let _ = sender.send(event);
    });
    Ok(())
}

fn read_frame(input: &mut impl Read, image: bool) -> io::Result<Frame> {
    let (width, height) = if image {
        let mut sizes = [0; 8];
        input.read_exact(&mut sizes)?;
        (
            u32::from_le_bytes(sizes[..4].try_into().unwrap()),
            u32::from_le_bytes(sizes[4..].try_into().unwrap()),
        )
    } else {
        (protocol::WIDTH, protocol::HEIGHT)
    };
    if width == 0
        || height == 0
        || width > protocol::MAX_IMAGE_SIDE
        || height > protocol::MAX_IMAGE_SIDE
    {
        return Err(io::Error::other("Invalid decoded image size"));
    }
    let mut pixels = vec![0; width as usize * height as usize * 4];
    input.read_exact(&mut pixels)?;
    Ok(Frame {
        width,
        height,
        pixels,
    })
}

fn attach_audio(
    playback: &mut Playback,
    path: &Path,
    events: Option<SyncSender<Event>>,
) -> io::Result<()> {
    let mut decoder = decode::child(path, "audio")?.spawn()?;
    let audio = decoder.stdout.take().unwrap();
    let stderr = error_reader(decoder.stderr.take().unwrap());
    playback.processes.push(decoder);
    let player = Command::new("paplay")
        .args([
            "--playback",
            "--raw",
            "--format",
            "s16",
            "--rate",
            "48000",
            "--channels",
            "2",
            "-",
        ])
        .stdin(audio)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    playback.processes.push(player);
    if let Some(events) = events {
        std::thread::spawn(move || {
            let error = stderr.join().unwrap_or_default();
            let _ = events.send(if error.is_empty() {
                Event::Finished
            } else {
                Event::Error(error)
            });
        });
    }
    Ok(())
}
