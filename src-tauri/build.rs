fn main() {
    let mut build = cc::Build::new();
    for package in ["webkit2gtk-4.1", "mpv", "epoxy", "egl"] {
        let library = pkg_config::probe_library(package).unwrap();
        build.includes(library.include_paths);
    }
    println!("cargo:rerun-if-changed=src/mpv_surface.c");
    build.file("src/mpv_surface.c").compile("mpv_surface");
    tauri_build::build()
}
