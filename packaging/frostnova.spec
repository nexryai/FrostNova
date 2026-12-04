Name:           frostnova
Version:        0.1.0
Release:        1%{?dist}
Summary:        File manager with photo and media viewers for Wayland desktops
License:        MIT
URL:            https://github.com/nexryai/FrostNova
Source0:        %{name}-%{version}.tar.gz
# The Rust release build does not emit debug information for a debugsource
# subpackage; Copr does not need the separate debuginfo packages.
%global debug_package %{nil}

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
BuildRequires:  webkit2gtk4.1-devel
BuildRequires:  polkit-devel
BuildRequires:  mpv-devel
BuildRequires:  libepoxy-devel
BuildRequires:  ffmpeg-free-devel
BuildRequires:  desktop-file-utils

Requires:       polkit
Requires:       hicolor-icon-theme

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
# Fedora's RPM flags contain GCC-only -specs= options that clang rejects.
# The Cargo configuration supplies the hardened clang flags instead.
unset CFLAGS CXXFLAGS CPPFLAGS LDFLAGS RUSTFLAGS
export CC=clang
export CXX=clang++
export AR=llvm-ar
export CARGO_HOME="$PWD/.cargo-home"
export XDG_CACHE_HOME="$PWD/.cache"
export COREPACK_ENABLE_DOWNLOAD_PROMPT=0
# Fedora's Node.js does not include Corepack, and the mockbuild user cannot
# install packages globally. npx fetches the pinned pnpm into its own cache.
npx --yes pnpm@10.28.1 install --frozen-lockfile
npx --yes pnpm@10.28.1 check
npx --yes pnpm@10.28.1 typecheck
npx --yes pnpm@10.28.1 build
cargo build --release --locked -p frostnova --features custom-protocol
cp assets/me.nexryai.frostnova.desktop .
sed -i 's|^Exec=.*|Exec=frostnova %f|' me.nexryai.frostnova.desktop
desktop-file-validate me.nexryai.frostnova.desktop

%check
# Fedora's RPM flags contain GCC-only -specs= options that clang rejects.
# The Cargo configuration supplies the hardened clang flags instead.
unset CFLAGS CXXFLAGS CPPFLAGS LDFLAGS RUSTFLAGS
export CC=clang
export CXX=clang++
export AR=llvm-ar
export CARGO_HOME="$PWD/.cargo-home"
cargo test --locked --workspace

%install
install -Dm755 target/release/frostnova %{buildroot}%{_bindir}/frostnova
install -Dm644 me.nexryai.frostnova.desktop %{buildroot}%{_datadir}/applications/me.nexryai.frostnova.desktop
install -Dm644 assets/frostnova.svg %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/me.nexryai.frostnova.svg

%files
%license LICENSE
%doc README.md
%{_bindir}/frostnova
%{_datadir}/applications/me.nexryai.frostnova.desktop
%{_datadir}/icons/hicolor/scalable/apps/me.nexryai.frostnova.svg

%changelog
* Fri Dec 04 2026 nexryai <nexryai@sda1.net> - 0.1.0-1
- Initial Fedora Copr package
