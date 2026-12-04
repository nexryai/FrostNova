Name:           frostnova
Version:        0.1.0
Release:        1%{?dist}
Summary:        File manager with photo and media viewers for Wayland desktops
License:        MIT
URL:            https://github.com/nexryai/FrostNova
Source0:        %{name}-%{version}.tar.gz

BuildRequires:  cargo
BuildRequires:  rust
%if 0%{?fedora} >= 45
BuildRequires:  nodejs22-npm
%else
BuildRequires:  nodejs-npm
%endif
BuildRequires:  clang
BuildRequires:  lld
BuildRequires:  llvm
BuildRequires:  gcc-c++
BuildRequires:  pkgconf-pkg-config
BuildRequires:  gtk3-devel
BuildRequires:  webkitgtk6.0-devel
BuildRequires:  polkit-devel
BuildRequires:  mpv-libs-devel
BuildRequires:  libepoxy-devel
BuildRequires:  desktop-file-utils

Requires:       polkit
Recommends:     ffmpeg-free

%description
FrostNova is a file manager with an integrated photo viewer, text editor,
PDF viewer and local media player for Sway, Hyprland and MangoWM. It uses a
Tauri window and a Rust backend, with the frontend embedded in one executable.
Landlock and seccomp restrict network access. FrostNova provides its own
process-scoped Polkit authentication agent for mounting storage and network
drives, so a separate desktop Polkit agent is not required.

%prep
%autosetup -p1

%build
export CARGO_HOME="$PWD/.cargo-home"
export XDG_CACHE_HOME="$PWD/.cache"
export COREPACK_ENABLE_DOWNLOAD_PROMPT=0
corepack enable
if ! command -v corepack >/dev/null; then
    # Fedora ships pnpm with npm rather than Corepack. Pin the same pnpm
    # release as the local toolchain so its lockfile remains authoritative.
    npm install --global --no-audit --no-fund pnpm@10.28.1
fi
pnpm install --frozen-lockfile
pnpm check
pnpm typecheck
pnpm build
cargo build --release --locked -p frostnova --features custom-protocol
cp assets/me.nexryai.frostnova.desktop .
sed -i 's|^Exec=.*|Exec=frostnova %f|' me.nexryai.frostnova.desktop
desktop-file-validate me.nexryai.frostnova.desktop

%install
install -Dm755 target/release/frostnova %{buildroot}%{_bindir}/frostnova
install -Dm644 me.nexryai.frostnova.desktop %{buildroot}%{_datadir}/applications/me.nexryai.frostnova.desktop
install -Dm644 assets/frostnova.svg %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/me.nexryai.frostnova.svg
install -Dm644 LICENSE %{buildroot}%{_licensedir}/frostnova/LICENSE
install -Dm644 README.md %{buildroot}%{_docdir}/frostnova/README.md

%check
cargo test --locked --workspace

%files
%license %{_licensedir}/frostnova/LICENSE
%doc %{_docdir}/frostnova/README.md
%{_bindir}/frostnova
%{_datadir}/applications/me.nexryai.frostnova.desktop
%{_datadir}/icons/hicolor/scalable/apps/me.nexryai.frostnova.svg

%changelog
* Fri Dec 04 2026 nexryai <nexryai@sda1.net> - 0.1.0-1
- Initial Fedora Copr package
