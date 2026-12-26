//! A process that becomes the program it was started for with only its standard streams open.
//!
//! Chromium leaves many of its files open to what its app starts: connections to the display,
//! the package's files, sockets. The daemon and an editor outlive the window and would hold
//! all of them, and pass them on to the agents.

use std::process::Command;

/// The first argument that turns the daemon's binary into this helper; the program and its
/// arguments follow.
pub const ARG: &str = "--exec-stdio-only";

/// Become the program named on the command line. Returns when this process was not started
/// for that. Call it first thing in `main`.
#[cfg(unix)]
pub fn run_if_asked() {
    use std::os::unix::process::CommandExt;

    let mut args = std::env::args_os().skip(1);
    if args.next().is_none_or(|arg| arg != ARG) {
        return;
    }
    let Some(program) = args.next() else { std::process::exit(2) };
    close_fds::set_fds_cloexec(3, &[]);
    let error = Command::new(&program).args(args).exec();
    eprintln!("cannot run {}: {error}", program.display());
    std::process::exit(127);
}

#[cfg(not(unix))]
pub fn run_if_asked() {}
