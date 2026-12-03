mod archive;
mod archive_name;
mod decode;
mod preview;
mod protocol;
mod transfer;
mod window;

use gtk::prelude::*;
use std::path::PathBuf;

fn main() -> gtk::glib::ExitCode {
    let path = std::env::args_os().nth(1).map(PathBuf::from);
    let app = gtk::Application::builder()
        .application_id("org.ekuos.SwayFinder")
        .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(move |app| window::open(app, path.as_deref()));
    app.run_with_args(&["sway-finder"])
}
