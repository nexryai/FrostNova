use std::{collections::BTreeSet, path::PathBuf};

/// Flags for the native surface on top of the hardening in `.cargo/config.toml`.
const STRICT_FLAGS: &[&str] = &[
    "-Wall",
    "-Wextra",
    "-Wpedantic",
    "-Wshadow",
    "-Wconversion",
    "-Wsign-conversion",
    "-Wformat=2",
    "-Wimplicit-fallthrough",
    "-Werror",
    // GTK calls back through C frames, which exceptions must not unwind.
    "-fno-exceptions",
    "-fno-rtti",
    "-fvisibility=hidden",
];

fn main() {
    println!("cargo:rerun-if-changed=native");
    native_code(
        "frostnova_surface",
        "native/player/surface.cpp",
        &["webkit2gtk-4.1", "mpv", "epoxy", "egl"],
        false,
    );
    native_code(
        "frostnova_polkit",
        "native/polkit/agent.cpp",
        &["polkit-agent-1"],
        false,
    );
    native_code(
        "frostnova_media",
        "native/media/probe.cpp",
        &["glib-2.0", "libavformat", "libavcodec", "libavutil"],
        true,
    );
    tauri_build::build()
}

fn native_code(name: &str, source: &str, packages: &[&str], defer_links: bool) {
    let mut build = cc::Build::new();
    // Optimize even in development builds, which _FORTIFY_SOURCE requires.
    build
        .cpp(true)
        .std("c++20")
        .opt_level(2)
        .include("native/include");
    let compiler = build.get_compiler();
    assert!(
        compiler.is_like_clang(),
        "Native code must be built with clang; set CXX=clang++ ({} is not clang)",
        compiler.path().display()
    );
    // System include paths keep third-party headers out of -Werror. The
    // compiler's own directories stay last so that `#include_next` works.
    let mut includes = BTreeSet::new();
    for package in packages {
        let mut config = pkg_config::Config::new();
        config.cargo_metadata(!defer_links);
        let library = config
            .probe(package)
            .unwrap_or_else(|error| panic!("{package} is required: {error}"));
        includes.extend(library.include_paths);
    }
    let defaults = [
        PathBuf::from("/usr/include"),
        PathBuf::from("/usr/local/include"),
    ];
    for path in includes
        .iter()
        .filter(|path| !defaults.contains(path) && !is_multiarch(path))
    {
        build.flag("-isystem").flag(path.as_os_str());
    }
    for flag in STRICT_FLAGS {
        build.flag(flag);
    }
    build.file(source).compile(name);
    // Link the libraries used by the static archive again after it. Fedora's
    // linker drops earlier libraries that appear unused under --as-needed.
    match name {
        "frostnova_surface" => println!("cargo:rustc-link-arg=-lepoxy"),
        "frostnova_polkit" => println!("cargo:rustc-link-arg=-lpolkit-agent-1"),
        "frostnova_media" => {
            println!("cargo:rustc-link-arg=-Wl,--no-as-needed");
            println!("cargo:rustc-link-arg=-lglib-2.0");
            for library in ["avformat", "avcodec", "avutil"] {
                println!("cargo:rustc-link-arg=-l{library}");
            }
        }
        _ => {}
    }
}

/// Debian's multiarch include directory, such as `/usr/include/x86_64-linux-gnu`.
fn is_multiarch(path: &std::path::Path) -> bool {
    path.parent() == Some(std::path::Path::new("/usr/include"))
        && path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.ends_with("-linux-gnu"))
}
