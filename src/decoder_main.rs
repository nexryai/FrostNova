mod archive_name;
mod protocol;
mod sandbox;
mod unpack;

use std::process::ExitCode;

fn main() -> ExitCode {
    let mode = std::env::args().nth(1).unwrap_or_default();
    match sandbox::run(&mode) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Decoder: {error}");
            ExitCode::FAILURE
        }
    }
}
