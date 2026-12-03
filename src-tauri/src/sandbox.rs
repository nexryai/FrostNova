//! Network restrictions for the FrostNova process.
//!
//! FrostNova never needs the network, so it forbids TCP for itself and for
//! every process it starts afterwards, including the WebKitGTK web and
//! network processes. The development build may still reach the Vite server.

use landlock::{
    ABI, Access, AccessNet, CompatLevel, Compatible, NetPort, Ruleset, RulesetAttr,
    RulesetCreatedAttr, RulesetStatus,
};
use std::error::Error;

/// The Vite development server port from `tauri.conf.json`.
const DEV_SERVER_PORT: u16 = 1420;

pub fn deny_network() -> Result<(), Box<dyn Error>> {
    // ABI 4 is the first version that controls TCP binding and connecting.
    let abi = ABI::V4;
    let mut ruleset = Ruleset::default()
        .set_compatibility(CompatLevel::HardRequirement)
        .handle_access(AccessNet::from_all(abi))?
        .create()?;
    if !cfg!(feature = "custom-protocol") {
        ruleset = ruleset.add_rule(NetPort::new(DEV_SERVER_PORT, AccessNet::ConnectTcp))?;
    }
    let status = ruleset.restrict_self()?;
    if status.ruleset != RulesetStatus::FullyEnforced {
        return Err("Landlock network restrictions are only partially enforced".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::net::{TcpListener, TcpStream};

    #[test]
    fn blocks_tcp_in_a_child_process() {
        // Restricting the test process would affect the other tests, so the
        // check runs in a forked child.
        let pid = unsafe { libc::fork() };
        assert!(pid >= 0);
        if pid == 0 {
            let code = match super::deny_network() {
                // Kernels without Landlock ABI 4 cannot run this check.
                Err(_) => 2,
                Ok(()) => {
                    let bind = TcpListener::bind("127.0.0.1:0").is_err();
                    let connect = TcpStream::connect("127.0.0.1:9")
                        .is_err_and(|error| error.kind() == std::io::ErrorKind::PermissionDenied);
                    if bind && connect { 0 } else { 1 }
                }
            };
            unsafe { libc::_exit(code) };
        }
        let mut status = 0;
        assert_eq!(unsafe { libc::waitpid(pid, &mut status, 0) }, pid);
        let code = libc::WEXITSTATUS(status);
        if code == 2 {
            eprintln!("Skipped: Landlock ABI 4 is unavailable");
            return;
        }
        assert_eq!(code, 0, "TCP was not blocked");
    }
}
