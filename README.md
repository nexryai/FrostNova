# FrostNova

A file manager with a photo viewer and a local media player for Sway,
Hyprland, and MangoWM. The interface is a Tauri window built with React and
shadcn/ui, and FrostNova ships as a single executable. Landlock and seccomp
block its network access.

The file browser has place shortcuts, a location field, history, a directory
filter, and grid and list views. Open a photo to browse other photos in the
same directory. Open a video to play it in the video player, or an audio file to
play it in the audio player, which queues the other audio files in the directory.
Text files open in the built-in editor within the current tab. The editor
highlights the syntax of common languages and formats and keeps unsaved
edits when you switch tabs. Other files open in their default application. Drag an item
onto a directory or a place in the sidebar to move it. Hold Ctrl when you release
it to copy instead. Dropping an item back into its own directory cancels the
operation. Files dropped from another application are copied into the directory
under the pointer. Right-click an item or the empty area for available actions,
or press the Menu key or Shift+F10. **Open With…** lists the applications that
handle the item, including FrostNova's own viewer or editor.

Copy or cut selected files to paste them into another Linux file manager.
Text applications can paste the absolute paths. Drag a selection to a terminal
that accepts text drops to insert its paths as shell-quoted arguments.

**Trash** in the sidebar lists items in the Trash, newest first, with their
original locations in the tooltip. Right-click an item to restore it or delete
it permanently, or right-click **Trash** to empty it. Drag items onto **Trash**
to move them there. Copying, moving, and deleting show their progress in the
status bar.

PDFs open in the current tab with a bundled PDF.js viewer, page navigation,
and zoom. The viewer renders pages to a canvas and does not run document
scripts, activate links or forms, or open attachments. It reads local PDFs
up to 64 MiB and does not support password-protected PDFs.

Drag across empty space to select items. Ctrl-click toggles individual items;
Shift-click selects a range in display order. Middle-click a directory or choose
**Open in New Tab** from its context menu. Choose **Add to Favorites** on a
directory (or on empty space for the current directory) to pin it beside the
XDG directories. Right-click the shortcut to remove it.

Double-click a ZIP, TAR, or compressed TAR archive to extract it into a new
directory in the current directory. The directory uses the archive name without its
extension, so `backup.tar.gz` becomes `backup/`. Existing files and directories are
left untouched. Standalone gzip, bzip2, XZ, and Zstandard files extract to a
directory containing the decompressed file.

## Build and launch

Build the executable in Docker. No Rust or Node.js toolchain, C compiler, or
development package is needed on the host.

```sh
docker buildx build --target artifact --output type=local,dest=out .
./out/frostnova
```

The build runs Biome, Clippy and the Rust tests before it
produces `out/frostnova`, which embeds the interface. If the default Docker
network cannot reach the package registries, add `--network host`. GitHub
Actions builds the same executable for each push and pull request and uploads
it as the `frostnova-linux-x86_64` artifact.

The app accepts a file or directory path as its first argument. To launch it from
a desktop menu, place `frostnova` in a directory in your `PATH` and copy
`assets/me.nexryai.frostnova.desktop` into
`${XDG_DATA_HOME:-$HOME/.local/share}/applications/`.

To make FrostNova the default application for local directories for your user,
open **Settings → Default file manager → Set as default**. FrostNova registers
the running executable if it does not already have a desktop entry. Keep the
executable at that location so the desktop can launch it.

If you installed the desktop entry manually, you can also set the default from
a terminal:

```sh
xdg-mime default me.nexryai.frostnova.desktop inode/directory
xdg-mime query default inode/directory
```

Applications that use the desktop MIME association, including `xdg-open .`,
can then open directories in FrostNova.

The host needs Linux 6.7 or later with Landlock enabled, WebKitGTK 4.1,
GTK 3, the Polkit agent library, libavformat, libavcodec and libmpv
(`libmpv.so.2`). The players decode audio and video with libmpv, so playback
supports the formats your FFmpeg build decodes.

## Fedora Copr

The repository includes `.copr/Makefile` and `packaging/frostnova.spec`. To
publish it, create a Copr project and an SCM package with these settings:

| Setting | Value |
| --- | --- |
| Package name | `frostnova` |
| Clone URL | `https://github.com/nexryai/FrostNova.git` |
| Committish | `main` |
| Subdirectory | *(empty)* |
| Spec file | `packaging/frostnova.spec` (blank also works) |
| Build SRPM from the source | **make srpm** |

Enable auto-rebuild in Copr to publish subsequent commits. If the Spec File
field is blank, Copr passes the repository root; `.copr/Makefile` then uses
`packaging/frostnova.spec`. `make srpm` generates an SRPM from the Git commit,
including the Rust and JavaScript lockfiles. During
the binary build, Copr downloads those locked dependencies, then builds the
frontend and the executable with Clang and LLD. The package installs the
executable in `/usr/bin` and the desktop entry in `/usr/share/applications`.
It does not change the user's default file manager or enable an external Polkit
agent.

To generate an SRPM locally as root (`.copr/Makefile` also runs on Copr):

```sh
make -f .copr/Makefile srpm outdir=/tmp/frostnova-srpm spec=packaging/frostnova.spec
```

Use a signed tag named `frostnova-0.1.0` for a release, where the tag name is
followed by the version from `packaging/frostnova.spec`. Releases are tagged in
this form so Copr's tag webhooks can identify the package.

## Shortcuts

| Shortcut | Action |
| --- | --- |
| Ctrl+L | Edit the path |
| Ctrl+F | Filter the current directory |
| Alt+Left / Alt+Right / Alt+Up | Back, forward, or parent directory |
| Arrow keys / Enter / Backspace | Select, open, or go to the parent directory |
| Ctrl+A / Shift+Arrow | Select all visible items or extend the selection |
| Ctrl+C / Ctrl+X / Ctrl+V | Copy, cut, or paste selected items across directories and tabs |
| Ctrl+Shift+N | New directory |
| F2 / Delete | Rename or move to Trash after confirmation |
| Shift+Delete | Delete permanently after confirmation |
| Menu / Shift+F10 | Open the context menu |
| Ctrl+H / F5 | Toggle hidden files or reload |
| Ctrl+, | Settings |
| Ctrl+T / Ctrl+W | Open a tab / close the current tab (the window if it is the last tab) |
| Esc | Leave theater mode or fullscreen, close the viewer, clear the filter, or cancel a drag |

The video player's settings (gear icon) select the audio track, chapter and
playback speed. In videos with chapters, the seek bar marks where each chapter
starts: hover over it to see the chapter at that point, and click a mark to
seek to the start of its chapter. libmpv reads the tracks and chapters.

The video player has two ways to fill the screen. **Theater mode** (T) makes the
window fullscreen and keeps the page around the video with its ambient light.
**Fullscreen** (F) shows only the video and its controls. Esc or the same button
returns to the window, and closing the player always leaves either mode.

In the players, Space plays or pauses, Left and Right seek by five seconds, and
M mutes. In the audio player, N and P play the next or previous track. In the
photo viewer, Left and Right show the previous or next photo. In the editor,
Ctrl+S saves, Ctrl+F searches, and Alt+Left returns to the files. FrostNova
asks before it closes an editor or the window with unsaved changes, and before
it overwrites a file that another program changed.

## Appearance

FrostNova uses one shadcn/ui design and does not load user stylesheets. Open
**Settings** to choose a light, dark or system theme and an accent color for
directories, the selection and other highlights. The Wayland app ID is
`me.nexryai.frostnova`.

The window has no title bar. Drag the header to move it in floating mode.

## External storage and file properties

**File Systems** in the sidebar lists the root directory and supported removable and hot-plug volumes
with a filesystem UUID. Select an unmounted volume to mount it at
`/var/frostnova/mnt/<UUID>`. Use its eject button to unmount it. Volumes mounted
elsewhere can be opened at their existing location.

Mounting uses `lsblk`, `blkid`, `mount`, and `umount` from util-linux, and does not need
GVfs. Install the release binary in a root-owned directory, for example:

```sh
sudo install -o root -g root -m 0755 out/frostnova /usr/local/bin/frostnova
```

Run `frostnova` as your normal user. Mounting requires the system Polkit
service and `/usr/bin/pkexec`. When Polkit asks for administrator
authentication, FrostNova shows its own dialog. The built-in agent is
registered only for the process that launches FrostNova's mount helpers; it
does not handle authentication for other applications. It can coexist with a
desktop agent, but does not require one. The conversation design was informed
by [Soteria](https://github.com/imvaskel/soteria); FrostNova uses
`libpolkit-agent` for the Polkit and PAM conversation.

Supported kernel filesystems include FAT, exFAT, NTFS
(via `ntfs3`), ext2/3/4, Btrfs, XFS, ISO 9660 and UDF. Filesystems with Unix
permissions keep their existing ownership and permissions.

In the **Network Drives** section, choose **Add Network Drive** and enter a
name and share address: `nas.example:/exports/files` for NFS v4 or
`//nas.example/public` for an SMB 3 share. Leave the username blank for guest
access, or enter `username` or `DOMAIN\username`. The list is saved locally
without contacting the server. Click a saved drive to mount and open it;
its eject button unmounts it. Install the kernel mount helpers for your
protocol (`nfs-utils` or `cifs-utils` on Fedora).

Mounts use `/var/frostnova/network/<uid>/<share-id>`. Only the Polkit-authorized
helper mounts them. For authenticated SMB, FrostNova asks for the password on
each mount. Only the username is saved; the password is passed to the helper
through a private descriptor.

Right-click an item and choose **Properties** to see its MIME type, size,
modification time, permissions, and ownership. The `file` utility improves MIME
detection. libavformat and libavcodec add codecs and stream details for audio
and video, and codecs, pixel formats, and dimensions for supported images. On
Fedora, install `file` for this metadata; the FFmpeg libraries come with
libmpv.
Properties also calculates MD5, SHA-256, and SHA-512 in the background and
offers a copy button for each checksum.

XDG user directories have dedicated icons. The configured Downloads directory
lists files and directories together, newest added first, with sections such
as Today, Yesterday, and Last week in both views. Date Added uses the
filesystem creation time, or the modification
time if creation time is unavailable.

## Network restrictions

FrostNova does not use the network. Before it starts the window, it applies a
Landlock ruleset that denies binding and connecting TCP sockets, and a seccomp
filter that refuses to create IPv4, IPv6 and packet sockets, which also covers
UDP, and blocks io_uring. Both restrictions also cover the WebKitGTK processes
it starts. Unix sockets stay available, so D-Bus and the Wayland connection
keep working. FrostNova refuses to start when the kernel cannot enforce
Landlock ABI 4. Development builds may connect only to the Vite server on
port 1420.

Files that FrostNova does not open itself start in their default application.
Because new processes inherit the restrictions, a helper forked before they
apply starts other applications. For the default application, it runs
`xdg-open` with an absolute path of a regular file, so it cannot open URLs.
For **Open With…**, it receives only a desktop entry ID, finds the entry in
the XDG data directories itself, and builds the command line from its `Exec`
key. Terminal applications start in the first available terminal emulator.

Photos load through Tauri's asset protocol, which serves only the photos you
open in the viewer. They support the formats WebKitGTK renders, such as PNG,
JPEG, GIF, WebP, AVIF, BMP and ICO.

Audio and video play in libmpv inside the FrostNova process, not in WebKitGTK,
and the content security policy allows no media URLs in the interface. libmpv
draws video with OpenGL into a GTK surface below the transparent webview, which
keeps the player controls on top; decoded frames never pass through the
JavaScript bridge. The ambient light around the video is drawn on the same
surface from every frame. The interface sends libmpv only the absolute path of
a local audio or video file and typed playback controls. libmpv loads no
configuration, scripts, external subtitle or audio files, or playlist
references, and the process-wide network restrictions also apply to it. It
uses hardware decoding when it is safe to (`hwdec=auto-safe`).

Archives are extracted by a child process that runs the same executable in a
hidden extraction mode. It receives the archive as a read-only standard input
and closes every other descriptor. Before it reads the archive, Landlock lets
it write only inside a staging directory and read nothing else, seccomp blocks
all sockets, and its address space is limited to 1 GiB. Entries that leave the
staging directory, links and special files abort the extraction. FrostNova moves
the staging directory into place only after the child succeeds.

## Development

The frontend lives in `src/` and the Tauri backend in `src-tauri/`. The video
player interface comes from
[twilight-cloud](https://github.com/nexryai/twilight-cloud). Run checks in
containers, for example:

```sh
docker run --rm -v "$PWD":/app -w /app node:24-bookworm-slim \
  sh -c 'corepack enable && pnpm install --frozen-lockfile && pnpm check && pnpm typecheck'
docker buildx build --target toolchain --load -t frostnova-toolchain .
docker run --rm -v "$PWD":/app -w /app frostnova-toolchain \
  sh -c 'mkdir -p dist && touch dist/index.html && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace'
```

The video surface is C++20 in `src-tauri/native/`, which exposes a C ABI to
`src-tauri/src/player.rs`. `.cargo/config.toml` builds all C and C++ code,
including that of `-sys` crates, with clang, archives it with `llvm-ar`, and
links the executable with clang and lld. C and C++ objects are compiled with
stack protectors, stack clash protection, control-flow protection (CET on
x86_64, PAC/BTI on aarch64), `_FORTIFY_SOURCE=3`, zero-initialized automatic
variables, and libstdc++ assertions. The executable is linked with full RELRO,
immediate binding, a non-executable stack, and separated code. The surface also
builds with `-Werror`, without exceptions or RTTI. The Docker build checks it
with `.clang-format` and `.clang-tidy` (clang 19 on Debian trixie, because the
list form of `Checks` needs clang-tidy 17 or later):

```sh
docker buildx build --target native-lint --load -t frostnova-native-lint .
docker run --rm -v "$PWD":/app -w /app frostnova-native-lint \
  sh -c 'clang-format-19 -i src-tauri/native/include/frostnova/player/*.hpp src-tauri/native/player/*.cpp'
```
