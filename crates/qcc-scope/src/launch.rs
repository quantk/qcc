//! A process that moves itself to a scope of its own and becomes the program it was started
//! for: same process, same terminal, same environment.
//!
//! For programs on a terminal, where the word a [`crate::gate`] waits for would be typed
//! into it for all to see.

use std::ffi::OsString;
use std::process::Command;

/// The first argument that turns the daemon's binary into a launcher. A label for the scope,
/// the program and its arguments follow.
pub const ARG: &str = "--exec-in-scope";

/// Become the program this process was started as a launcher for, in the cgroup it was
/// started in when systemd does not give it one. Returns when it was not. Call it first
/// thing in `main`.
#[cfg(unix)]
pub fn run_if_asked() {
    use std::os::unix::process::CommandExt;

    let mut args = std::env::args_os().skip(1);
    if args.next().is_none_or(|arg| arg != ARG) {
        return;
    }
    let (Some(label), Some(program)) = (args.next(), args.next()) else { std::process::exit(2) };
    if let Some(systemd) =
        std::env::var_os("XDG_RUNTIME_DIR").and_then(|dir| crate::Systemd::at(dir.into()))
    {
        let _ = systemd.session_scope(
            std::process::id(),
            &program.to_string_lossy(),
            &label.to_string_lossy(),
        );
    }
    let args: Vec<OsString> = args.collect();
    let error = Command::new(&program).args(args).exec();
    eprintln!("cannot run {}: {error}", program.display());
    std::process::exit(127);
}

#[cfg(not(unix))]
pub fn run_if_asked() {}
