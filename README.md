# sway-finder

A GTK 4 file manager with a photo viewer and a local media player for Sway,
Hyprland, and MangoWM. The file browser has place shortcuts, a location field,
history, a folder filter, and grid and list views. Open a photo to browse other
photos in the same folder. Open a video or audio file to access playback controls.
Drag an item onto a folder or a sidebar destination to move it within the
window. Hold Ctrl to copy. Drop an item back into its current folder to cancel
the operation. Drops from another application
copy local files into the target folder. Right-click an item or the empty
area for available actions. Double-click a ZIP, TAR, or compressed TAR archive
to extract it into a new folder in the current directory. The folder uses the
archive name without its extension, so `backup.tar.gz` becomes `backup/`.
Existing files and folders are left untouched. Standalone gzip, bzip2, XZ, and
Zstandard files extract to a folder containing the decompressed file.

## Build and launch

Build the executables in Docker and keep them together. No Rust toolchain, C
compiler, or development packages are needed on the host.

```sh
docker buildx build --target artifact --output type=local,dest=dist .
docker buildx build -f Dockerfile.ffmpeg --output type=local,dest=dist .
./dist/sway-finder
```

The app accepts a file or folder path as its first argument. To launch it from
a desktop menu, place all three executables in a directory in your `PATH` and copy
`assets/org.ekuos.SwayFinder.desktop` into
`${XDG_DATA_HOME:-$HOME/.local/share}/applications/`.

The host needs GTK 4.8 or later, Adwaita icons, and `paplay` for a PulseAudio or
PipeWire Pulse server. Rust crates and both decoder executables link
statically. The GTK executable uses shared GTK, GLib, and Linux desktop
libraries. The FFmpeg image builds from the signed upstream source under the
LGPL.

## File browser shortcuts

| Shortcut | Action |
| --- | --- |
| Ctrl+L | Edit the path |
| Alt+Left / Alt+Right / Alt+Up | Back, forward, or parent folder |
| Ctrl+C / Ctrl+X / Ctrl+V | Copy, cut, or paste one item within the window |
| Ctrl+Shift+N | New folder |
| F2 / Delete | Rename or move to Trash after confirmation |
| Ctrl+H / F5 | Toggle hidden files or refresh |
| Esc | Close the preview or clear the filter |

## Appearance

The app loads GTK CSS from `${XDG_CONFIG_HOME:-$HOME/.config}/sway-finder/style.css`.
The bundled stylesheet is in `assets/style.css`. Use `.finder-drag-preview`
to style the card under the pointer and `.finder-drop-target:drop(active)`
to style the active drop destination.

MangoWM sessions use the same 0.64 background alpha as the local Foot preset.
On another compositor, set `SWAY_FINDER_TRANSPARENT=1` before launching the
app to enable that appearance. Set `SWAY_FINDER_OPAQUE=1` for an opaque window.
The Wayland app ID is `org.ekuos.SwayFinder` for compositor rules. Set
background blur in the compositor and adjust the alpha in CSS.

```css
window.finder.transparent {
  background-color: rgba(10, 10, 10, 0.64);
}
```

## Decoder isolation

Photo and media previews and archive extraction require Landlock ABI 6.
The browser passes the input as a read-only file descriptor to a fresh decoder
process. The decoder closes extra descriptors, enforces Landlock, limits
memory, and blocks socket creation with seccomp. For archive extraction, it
can write to a temporary output folder. The browser receives bounded RGBA
frames from the photo and video decoder. Audio playback forwards raw PCM to `paplay`.

Photo previews support PNG, JPEG, WebP, GIF, BMP, TIFF, and ICO. Animated
photos show their first frame. Playback supports common MP4, WebM, Matroska,
AVI, WAV, MP3, FLAC, Ogg and AAC files depending on the streams they contain.
