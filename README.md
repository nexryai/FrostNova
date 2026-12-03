# FrostNova

A file manager with a photo viewer and a local media player for Sway,
Hyprland, and MangoWM. The interface is a Tauri window built with React and
shadcn/ui. Every photo, video, audio file and archive that FrostNova opens is
decoded by a sandboxed helper process, never by the window or its webview.

The file browser has place shortcuts, a location field, history, a folder
filter, and grid and list views. Open a photo to browse other photos in the
same folder. Open a video or audio file to play it in the player. Drag an item
onto a folder or a place in the sidebar to move it. Hold Ctrl when you release
it to copy instead. Dropping an item back into its own folder cancels the
operation. Files dropped from another application are copied into the folder
under the pointer. Right-click an item or the empty area for available actions.

Double-click a ZIP, TAR, or compressed TAR archive to extract it into a new
folder in the current directory. The folder uses the archive name without its
extension, so `backup.tar.gz` becomes `backup/`. Existing files and folders are
left untouched. Standalone gzip, bzip2, XZ, and Zstandard files extract to a
folder containing the decompressed file.

## Build and launch

Build the executables in Docker and keep them together. No Rust or Node.js
toolchain, C compiler, or development package is needed on the host.

```sh
docker buildx build --target artifact --output type=local,dest=out .
docker buildx build -f Dockerfile.ffmpeg --output type=local,dest=out .
./out/frostnova
```

The first build runs formatting checks, ESLint, Clippy and the Rust tests
before it produces `frostnova`, `frostnova-decoder` and `frostnova-ffmpeg`. If
the default Docker network cannot reach the package registries, add
`--network host`.

The app accepts a file or folder path as its first argument. To launch it from
a desktop menu, place all three executables in a directory in your `PATH` and
copy `assets/org.ekuos.FrostNova.desktop` into
`${XDG_DATA_HOME:-$HOME/.local/share}/applications/`.

The host needs WebKitGTK 4.1 and GTK 3. Audio plays through WebKitGTK's
GStreamer output, so install the GStreamer base and good plugins for sound.
Videos still play without an audio output. Rust crates and both decoder
executables link statically. The FFmpeg image builds from the signed upstream
source under the LGPL.

## Shortcuts

| Shortcut | Action |
| --- | --- |
| Ctrl+L | Edit the path |
| Ctrl+F | Filter the current folder |
| Alt+Left / Alt+Right / Alt+Up | Back, forward, or parent folder |
| Arrow keys / Enter / Backspace | Select, open, or go to the parent folder |
| Ctrl+C / Ctrl+X / Ctrl+V | Copy, cut, or paste one item within the window |
| Ctrl+Shift+N | New folder |
| F2 / Delete | Rename or move to Trash after confirmation |
| Ctrl+H / F5 | Toggle hidden files or reload |
| Ctrl+, | Settings |
| Ctrl+W | Close the window |
| Esc | Close the viewer, clear the filter, or cancel a drag |

In the player, Space plays or pauses, Left and Right seek by five seconds, and
M mutes. In the photo viewer, Left and Right show the previous or next photo.

## Appearance

FrostNova uses one shadcn/ui design and does not load user stylesheets. Open
**Settings** to choose a light, dark or system theme and to set the window
opacity. Below 100%, the window background lets the desktop show through, so a
compositor can blur it. The Wayland app ID is `org.ekuos.FrostNova`.

| Compositor | Blur configuration |
| --- | --- |
| SwayFX | `for_window [app_id="org.ekuos.FrostNova"] blur enable` |
| Hyprland | Enable `decoration:blur:enabled`. Transparent windows are blurred. |
| MangoWM | Set `blur=1` in `config.conf`. |

Transparency needs WebKitGTK's accelerated compositing. If you set
`WEBKIT_DISABLE_COMPOSITING_MODE=1` to work around a graphics driver problem,
keep the opacity at 100%.

The window has no title bar. Drag the header to move it in floating mode.

## Decoder isolation

Photo and media previews and archive extraction require Landlock ABI 6.
The window passes the input as a read-only file descriptor to a fresh decoder
process. The decoder closes extra descriptors, enforces Landlock, limits
memory, and blocks socket creation with seccomp. For archive extraction, it
can write to a temporary output folder. The decoder accepts only numeric
arguments after its mode, so the window cannot pass options to FFmpeg.

The webview receives only decoded data: bounded RGBA photos, fixed-size RGBA
video frames at 24 frames per second and at most 960×540, and 48 kHz PCM
audio. It draws frames on a canvas and schedules the samples with Web Audio.
The content security policy blocks images and media elements, so WebKitGTK
does not decode untrusted files. Seeking and speed changes restart the decoder
at the new position, and speed changes keep the pitch.

Photo previews support PNG, JPEG, WebP, GIF, BMP, TIFF, and ICO. Animated
photos show their first frame. Playback supports common MP4, WebM, Matroska,
AVI, WAV, MP3, FLAC, Ogg and AAC files depending on the streams they contain.

## Development

The frontend lives in `src/`, the Tauri backend in `src-tauri/`, and the
decoder in `crates/decoder/`. The video player interface comes from
[twilight-cloud](https://github.com/nexryai/twilight-cloud). Run checks in
containers, for example:

```sh
docker run --rm -v "$PWD":/app -w /app node:24-bookworm-slim \
  sh -c 'corepack enable && pnpm install --frozen-lockfile && pnpm lint && pnpm typecheck'
docker buildx build --target toolchain --load -t frostnova-toolchain .
docker run --rm -v "$PWD":/app -w /app frostnova-toolchain \
  sh -c 'mkdir -p dist && touch dist/index.html && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace'
```
