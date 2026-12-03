//! Restrictions for the FrostNova process and its extraction child.
//!
//! FrostNova never needs the network. Before the window starts, Landlock
//! denies TCP and seccomp denies Internet and packet sockets, which also
//! covers UDP. Both apply to every process FrostNova starts afterwards,
//! including the WebKitGTK web and network processes. The development build
//! may still reach the Vite server.
//!
//! Archives are extracted by a child process that can write only inside its
//! staging folder, cannot create sockets, and has a memory limit.

use landlock::{
    ABI, Access, AccessFs, AccessNet, CompatLevel, Compatible, NetPort, PathBeneath, PathFd,
    Ruleset, RulesetAttr, RulesetCreatedAttr, RulesetStatus,
};
use std::{error::Error, io, path::Path};

#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
compile_error!("The seccomp filters support only x86_64 and aarch64");

/// The Vite development server port from `tauri.conf.json`.
const DEV_SERVER_PORT: u16 = 1420;
/// The address space limit of the extraction child.
pub const EXTRACTION_MEMORY: u64 = 1024 * 1024 * 1024;
/// Landlock ABI 4 is the first version that controls TCP.
const ABI_VERSION: ABI = ABI::V4;

/// Denies network access to this process and every process it starts.
pub fn deny_network() -> Result<(), Box<dyn Error>> {
    let mut ruleset = Ruleset::default()
        .set_compatibility(CompatLevel::HardRequirement)
        .handle_access(AccessNet::from_all(ABI_VERSION))?
        .create()?;
    if !cfg!(feature = "custom-protocol") {
        ruleset = ruleset.add_rule(NetPort::new(DEV_SERVER_PORT, AccessNet::ConnectTcp))?;
    }
    if ruleset.restrict_self()?.ruleset != RulesetStatus::FullyEnforced {
        return Err("Landlock network restrictions are only partially enforced".into());
    }
    // Landlock covers TCP only. Unix sockets stay available for Wayland and D-Bus.
    install_filter(&[libc::SYS_io_uring_setup], INTERNET_FAMILIES)?;
    Ok(())
}

/// Confines the extraction child to writing inside `output`.
pub fn restrict_extraction(output: &Path) -> Result<(), Box<dyn Error>> {
    let ruleset = Ruleset::default()
        .set_compatibility(CompatLevel::HardRequirement)
        .handle_access(AccessFs::from_all(ABI_VERSION))?
        .handle_access(AccessNet::from_all(ABI_VERSION))?
        .create()?
        .add_rule(PathBeneath::new(
            PathFd::new(output)?,
            AccessFs::WriteFile | AccessFs::ReadDir | AccessFs::MakeDir | AccessFs::MakeReg,
        ))?;
    if ruleset.restrict_self()?.ruleset != RulesetStatus::FullyEnforced {
        return Err("Landlock is unavailable or only partially enforced".into());
    }
    install_filter(
        &[
            libc::SYS_socket,
            libc::SYS_socketpair,
            libc::SYS_io_uring_setup,
            libc::SYS_ptrace,
            libc::SYS_process_vm_readv,
            libc::SYS_process_vm_writev,
            libc::SYS_pidfd_getfd,
        ],
        &[],
    )?;
    let limit = libc::rlimit {
        rlim_cur: EXTRACTION_MEMORY,
        rlim_max: EXTRACTION_MEMORY,
    };
    if unsafe { libc::setrlimit(libc::RLIMIT_AS, &limit) } != 0 {
        return Err(io::Error::last_os_error().into());
    }
    Ok(())
}

const INTERNET_FAMILIES: &[libc::c_int] = &[libc::AF_INET, libc::AF_INET6, libc::AF_PACKET];

/// Installs a seccomp filter that fails `syscalls` and sockets of `families`
/// with `EPERM`, and kills the process on a foreign system call ABI.
fn install_filter(syscalls: &[libc::c_long], families: &[libc::c_int]) -> io::Result<()> {
    #[cfg(target_arch = "x86_64")]
    const ARCH: u32 = 0xc000_003e;
    #[cfg(target_arch = "aarch64")]
    const ARCH: u32 = 0xc000_00b7;
    const LOAD: u16 = 0x20; // BPF_LD | BPF_W | BPF_ABS
    const EQUAL: u16 = 0x15; // BPF_JMP | BPF_JEQ | BPF_K
    const AT_LEAST: u16 = 0x35; // BPF_JMP | BPF_JGE | BPF_K
    const RETURN: u16 = 0x06; // BPF_RET | BPF_K
    const KILL: u32 = 0x8000_0000; // SECCOMP_RET_KILL_PROCESS
    const ALLOW: u32 = 0x7fff_0000;
    const DENY: u32 = 0x0005_0000 | libc::EPERM as u32; // SECCOMP_RET_ERRNO
    // Offsets in struct seccomp_data. The first argument's low word comes
    // first on little-endian targets.
    const NUMBER: u32 = 0;
    const ARCHITECTURE: u32 = 4;
    const FIRST_ARGUMENT: u32 = 16;

    let statement = |code, k| libc::sock_filter {
        code,
        jt: 0,
        jf: 0,
        k,
    };
    let jump = |code, k, jt, jf| libc::sock_filter { code, jt, jf, k };
    let mut filters = vec![
        statement(LOAD, ARCHITECTURE),
        jump(EQUAL, ARCH, 1, 0),
        statement(RETURN, KILL),
        statement(LOAD, NUMBER),
        // Refuse the x32 ABI, whose numbers would bypass the checks below.
        jump(AT_LEAST, 0x4000_0000, 0, 1),
        statement(RETURN, KILL),
    ];
    for &syscall in syscalls {
        filters.push(jump(EQUAL, syscall as u32, 0, 1));
        filters.push(statement(RETURN, DENY));
    }
    if !families.is_empty() {
        let skip = u8::try_from(families.len() * 2 + 2).expect("too many socket families");
        filters.push(jump(EQUAL, libc::SYS_socket as u32, 0, skip));
        filters.push(statement(LOAD, FIRST_ARGUMENT));
        for &family in families {
            filters.push(jump(EQUAL, family as u32, 0, 1));
            filters.push(statement(RETURN, DENY));
        }
        filters.push(statement(RETURN, ALLOW));
    }
    filters.push(statement(RETURN, ALLOW));
    let program = libc::sock_fprog {
        len: filters.len() as u16,
        filter: filters.as_mut_ptr(),
    };
    // Seccomp filters require no_new_privs unless the caller is privileged.
    if unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // The kernel copies the program before prctl returns. Threads started
    // later inherit the filter.
    if unsafe { libc::prctl(libc::PR_SET_SECCOMP, libc::SECCOMP_MODE_FILTER, &program) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        io::{ErrorKind, Write},
        net::{TcpListener, TcpStream, UdpSocket},
        os::unix::net::UnixStream,
    };

    /// Exit code of a child that cannot apply the restrictions on this kernel.
    const UNSUPPORTED: i32 = 2;

    /// Runs `check` in a forked child, because restrictions cannot be lifted
    /// and would affect the other tests.
    fn in_child(check: impl FnOnce() -> Option<bool>) {
        let pid = unsafe { libc::fork() };
        assert!(pid >= 0);
        if pid == 0 {
            let code = match check() {
                None => UNSUPPORTED,
                Some(true) => 0,
                Some(false) => 1,
            };
            unsafe { libc::_exit(code) };
        }
        let mut status = 0;
        assert_eq!(unsafe { libc::waitpid(pid, &mut status, 0) }, pid);
        assert!(libc::WIFEXITED(status), "the child crashed");
        match libc::WEXITSTATUS(status) {
            UNSUPPORTED => eprintln!("Skipped: Landlock ABI 4 is unavailable"),
            code => assert_eq!(code, 0, "a restriction was not enforced"),
        }
    }

    /// Reports every failed check on standard error.
    fn all<const N: usize>(checks: [(&str, bool); N]) -> Option<bool> {
        for (name, passed) in checks {
            if !passed {
                eprintln!("Not enforced: {name}");
            }
        }
        Some(checks.iter().all(|(_, passed)| *passed))
    }

    fn denied<T>(result: std::io::Result<T>) -> bool {
        result.is_err_and(|error| error.kind() == ErrorKind::PermissionDenied)
    }

    #[test]
    fn blocks_tcp_and_udp_but_keeps_unix_sockets() {
        in_child(|| {
            super::deny_network().ok()?;
            all([
                ("TCP bind", TcpListener::bind("127.0.0.1:0").is_err()),
                ("TCP connect", denied(TcpStream::connect("127.0.0.1:9"))),
                ("UDP over IPv4", denied(UdpSocket::bind("127.0.0.1:0"))),
                ("UDP over IPv6", denied(UdpSocket::bind("[::1]:0"))),
                ("Unix sockets", UnixStream::pair().is_ok()),
            ])
        });
    }

    #[test]
    fn confines_extraction() {
        let root = tempfile::tempdir().unwrap();
        let output = root.path().join("output");
        fs::create_dir(&output).unwrap();
        fs::write(root.path().join("secret"), b"secret").unwrap();
        in_child(|| {
            super::restrict_extraction(&output).ok()?;
            let too_large = super::EXTRACTION_MEMORY as usize;
            all([
                (
                    "create a directory",
                    fs::create_dir(output.join("nested")).is_ok(),
                ),
                (
                    // Extraction creates new write-only files, like this.
                    "create a file",
                    fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(output.join("nested/file"))
                        .and_then(|mut file| file.write_all(b"ok"))
                        .is_ok(),
                ),
                ("read outside", denied(fs::read(root.path().join("secret")))),
                (
                    "write outside",
                    denied(fs::write(root.path().join("outside"), b"x")),
                ),
                ("UDP", denied(UdpSocket::bind("127.0.0.1:0"))),
                ("Unix sockets", UnixStream::pair().is_err()),
                (
                    "memory limit",
                    Vec::<u8>::new().try_reserve_exact(too_large).is_err(),
                ),
            ])
        });
    }
}
