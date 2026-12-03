use crate::protocol::{HEIGHT, MAX_IMAGE_SIDE, WIDTH};
use image::{ImageReader, Limits, imageops::FilterType};
use landlock::{
    ABI, Access, AccessFs, AccessNet, CompatLevel, Compatible, PathBeneath, PathFd, Ruleset,
    RulesetAttr, RulesetCreatedAttr, RulesetStatus, Scope,
};
use std::{
    error::Error,
    fs::File,
    io::{self, BufReader, Write},
    os::unix::process::CommandExt,
    path::Path,
    process::Command,
};

fn restrict(decoder: Option<&Path>, output: Option<&Path>) -> Result<(), Box<dyn Error>> {
    let abi = ABI::V6;
    let mut rules = Ruleset::default()
        .set_compatibility(CompatLevel::HardRequirement)
        .handle_access(AccessFs::from_all(abi))?
        .handle_access(AccessNet::from_all(abi))?
        .scope(Scope::AbstractUnixSocket | Scope::Signal)?
        .create()?;
    if let Some(path) = decoder {
        rules = rules.add_rule(PathBeneath::new(
            PathFd::new(path)?,
            AccessFs::ReadFile | AccessFs::Execute,
        ))?;
    }
    if let Some(path) = output {
        rules = rules.add_rule(PathBeneath::new(
            PathFd::new(path)?,
            AccessFs::WriteFile | AccessFs::ReadDir | AccessFs::MakeDir | AccessFs::MakeReg,
        ))?;
    }
    if rules.restrict_self()?.ruleset != RulesetStatus::FullyEnforced {
        return Err("Landlock is unavailable or only partially enforced".into());
    }
    // Block socket creation, including UDP, which Landlock does not cover.
    restrict_syscalls()?;
    let limit = libc::rlimit {
        rlim_cur: 1024 * 1024 * 1024,
        rlim_max: 1024 * 1024 * 1024,
    };
    if unsafe { libc::setrlimit(libc::RLIMIT_AS, &limit) } != 0 {
        return Err(io::Error::last_os_error().into());
    }
    Ok(())
}

fn restrict_syscalls() -> io::Result<()> {
    #[cfg(target_arch = "x86_64")]
    const ARCH: u32 = 0xc000_003e;
    #[cfg(target_arch = "aarch64")]
    const ARCH: u32 = 0xc000_00b7;
    let statement = |code, k| libc::sock_filter {
        code,
        jt: 0,
        jf: 0,
        k,
    };
    let jump = |code, k, jt, jf| libc::sock_filter { code, jt, jf, k };
    let mut filters = vec![
        statement(0x20, 4),
        jump(0x15, ARCH, 1, 0),
        statement(0x06, 0x8000_0000),
        statement(0x20, 0),
        jump(0x35, 0x4000_0000, 0, 1),
        statement(0x06, 0x8000_0000),
    ];
    for syscall in [
        libc::SYS_socket,
        libc::SYS_socketpair,
        libc::SYS_io_uring_setup,
        libc::SYS_ptrace,
        libc::SYS_process_vm_readv,
        libc::SYS_process_vm_writev,
        libc::SYS_pidfd_getfd,
    ] {
        filters.push(jump(0x15, syscall as u32, 0, 1));
        filters.push(statement(0x06, 0x0005_0000 | libc::EPERM as u32));
    }
    filters.push(statement(0x06, 0x7fff_0000));
    let program = libc::sock_fprog {
        len: filters.len() as u16,
        filter: filters.as_mut_ptr(),
    };
    // The kernel copies the BPF program before prctl returns.
    if unsafe { libc::prctl(libc::PR_SET_SECCOMP, libc::SECCOMP_MODE_FILTER, &program) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub fn run(mode: &str) -> Result<(), Box<dyn Error>> {
    // The decoder needs only the input file, output pipe and error pipe.
    if unsafe { libc::syscall(libc::SYS_close_range, 3u32, u32::MAX, 0u32) } != 0 {
        return Err(io::Error::last_os_error().into());
    }
    if mode == "archive" {
        let mut args = std::env::args_os().skip(2);
        let directory = args.next().ok_or("Missing extraction directory")?;
        let name = args.next().ok_or("Missing archive filename")?;
        let directory = Path::new(&directory);
        restrict(None, Some(directory))?;
        let input = unsafe { <File as std::os::fd::FromRawFd>::from_raw_fd(0) };
        return crate::unpack::extract(input, directory, &name);
    }
    if mode == "image" {
        restrict(None, None)?;
        let input = unsafe { <File as std::os::fd::FromRawFd>::from_raw_fd(0) };
        let mut reader = ImageReader::new(BufReader::new(input)).with_guessed_format()?;
        let mut limits = Limits::default();
        limits.max_image_width = Some(12_000);
        limits.max_image_height = Some(12_000);
        limits.max_alloc = Some(256 * 1024 * 1024);
        reader.limits(limits);
        let decoded = reader.decode()?;
        let image = if decoded.width() > MAX_IMAGE_SIDE || decoded.height() > MAX_IMAGE_SIDE {
            decoded
                .resize(MAX_IMAGE_SIDE, MAX_IMAGE_SIDE, FilterType::Triangle)
                .into_rgba8()
        } else {
            decoded.into_rgba8()
        };
        let mut output = io::stdout().lock();
        output.write_all(&image.width().to_le_bytes())?;
        output.write_all(&image.height().to_le_bytes())?;
        output.write_all(image.as_raw())?;
        return Ok(());
    }

    let decoder = std::env::current_exe()?.with_file_name("sway-finder-ffmpeg");
    if !decoder.is_file() {
        return Err("The bundled sway-finder-ffmpeg decoder is missing".into());
    }
    let mut command = Command::new(&decoder);
    command.args([
        "-hide_banner",
        "-nostdin",
        "-loglevel",
        "error",
        "-max_alloc",
        "134217728",
        "-filter_threads",
        "2",
        "-threads",
        "2",
        "-protocol_whitelist",
        "fd,pipe",
    ]);
    if mode != "poster" {
        command.args(["-readrate", "1"]);
    }
    command.args(["-fd", "0", "-i", "fd:"]);
    match mode {
        "video" | "poster" => {
            let filter = format!(
                "scale={WIDTH}:{HEIGHT}:force_original_aspect_ratio=decrease,pad={WIDTH}:{HEIGHT}:(ow-iw)/2:(oh-ih)/2,fps=24"
            );
            command.args(["-map", "0:v:0", "-an", "-sn", "-dn", "-vf", &filter]);
            if mode == "poster" {
                command.args(["-frames:v", "1"]);
            }
            command.args([
                "-threads", "1", "-pix_fmt", "rgba", "-f", "rawvideo", "pipe:1",
            ]);
        }
        "audio" => {
            command.args([
                "-map", "0:a:0", "-vn", "-sn", "-dn", "-ac", "2", "-ar", "48000", "-f", "s16le",
                "pipe:1",
            ]);
        }
        _ => return Err("Unknown decoder mode".into()),
    }
    restrict(Some(&decoder), None)?;
    Err(command.exec().into())
}
