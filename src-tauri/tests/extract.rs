//! Runs the frostnova executable in its archive extraction mode.

use std::{
    fs::{self, File},
    io::Write,
    path::Path,
    process::{Command, Output, Stdio},
};

const EXTRACT_MODE: &str = "--frostnova-extract-archive";

/// Extracts `archive` into `output`, or returns None without Landlock ABI 4.
fn extract(archive: &Path, output: &Path) -> Option<Output> {
    let result = Command::new(env!("CARGO_BIN_EXE_frostnova"))
        .arg(EXTRACT_MODE)
        .arg(output)
        .arg(archive.file_name().unwrap())
        .stdin(File::open(archive).unwrap())
        .stdout(Stdio::null())
        .output()
        .unwrap();
    if String::from_utf8_lossy(&result.stderr).contains("requires Landlock") {
        eprintln!("Skipped: Landlock ABI 4 is unavailable");
        return None;
    }
    Some(result)
}

#[test]
fn extracts_a_compressed_tar() {
    let root = tempfile::tempdir().unwrap();
    let archive = root.path().join("bundle.tar.gz");
    let encoder = flate2::write::GzEncoder::new(
        File::create(&archive).unwrap(),
        flate2::Compression::default(),
    );
    let mut builder = tar::Builder::new(encoder);
    let mut header = tar::Header::new_gnu();
    header.set_size(5);
    header.set_mode(0o644);
    header.set_cksum();
    builder
        .append_data(&mut header, "inner/hello.txt", &b"hello"[..])
        .unwrap();
    builder.into_inner().unwrap().finish().unwrap();
    let output = root.path().join("staging");
    fs::create_dir(&output).unwrap();

    let Some(result) = extract(&archive, &output) else {
        return;
    };
    assert!(result.status.success(), "{result:?}");
    assert_eq!(fs::read(output.join("inner/hello.txt")).unwrap(), b"hello");
}

#[test]
fn rejects_entries_that_escape() {
    let root = tempfile::tempdir().unwrap();
    let archive = root.path().join("evil.zip");
    let mut writer = zip::ZipWriter::new(File::create(&archive).unwrap());
    writer
        .start_file("../escape.txt", zip::write::SimpleFileOptions::default())
        .unwrap();
    writer.write_all(b"x").unwrap();
    writer.finish().unwrap();
    let output = root.path().join("staging");
    fs::create_dir(&output).unwrap();

    let Some(result) = extract(&archive, &output) else {
        return;
    };
    assert!(!result.status.success());
    assert!(!root.path().join("escape.txt").exists());
}

#[test]
fn decompresses_a_single_file_into_the_staging_folder() {
    let root = tempfile::tempdir().unwrap();
    let archive = root.path().join("plain.txt.gz");
    let mut encoder = flate2::write::GzEncoder::new(
        File::create(&archive).unwrap(),
        flate2::Compression::default(),
    );
    encoder.write_all(b"text").unwrap();
    encoder.finish().unwrap();
    let output = root.path().join("staging");
    fs::create_dir(&output).unwrap();
    let Some(result) = extract(&archive, &output) else {
        return;
    };
    assert!(result.status.success(), "{result:?}");
    assert_eq!(fs::read(output.join("plain.txt")).unwrap(), b"text");
    assert_eq!(
        fs::read_dir(root.path()).unwrap().count(),
        2,
        "the child created files outside the staging folder"
    );
}
