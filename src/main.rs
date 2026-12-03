mod decode;
mod preview;
mod transfer;
mod window;

use gtk::prelude::*;
use std::path::PathBuf;

fn main() -> gtk::glib::ExitCode {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    if first.as_deref() == Some(std::ffi::OsStr::new("--decode")) {
        let mode = args
            .next()
            .and_then(|arg| arg.into_string().ok())
            .unwrap_or_default();
        return match decode::run(&mode) {
            Ok(()) => gtk::glib::ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("Decoder: {error}");
                gtk::glib::ExitCode::FAILURE
            }
        };
    }

    let path = first.map(PathBuf::from);
    let app = gtk::Application::builder()
        .application_id("org.ekuos.SwayFinder")
        .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(move |app| window::open(app, path.as_deref()));
    app.run_with_args(&["sway-finder"])
}
