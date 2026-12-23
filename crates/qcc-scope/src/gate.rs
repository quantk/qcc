//! A process that waits to be told before it becomes the program it was started for.
//!
//! A process is moved to its scope after it has started, and what it has started by then
//! stays behind. So the daemon starts itself in the program's place, moves that, and only
//! then lets it `exec` the program: same process, same stdio, same environment.

use std::ffi::OsString;
use std::io::Read;
use std::process::Command;

/// The first argument that turns the daemon's binary into a gate; the program and its
/// arguments follow.
pub const ARG: &str = "--exec-when-told";

/// What the gate waits for on its standard input. Everything after it is the program's.
pub const GO: &[u8] = b"\n";

/// Become the program this process was started as a gate for. Returns when it was not.
/// Call it first thing in `main`.
#[cfg(unix)]
pub fn run_if_asked() {
    use std::os::unix::process::CommandExt;

    let mut args = std::env::args_os().skip(1);
    if args.next().is_none_or(|arg| arg != ARG) {
        return;
    }
    let Some(program) = args.next() else { std::process::exit(2) };
    // Without the word there is nobody left to run the program for.
    if !told_to_go() {
        std::process::exit(1);
    }
    let args: Vec<OsString> = args.collect();
    let error = Command::new(&program).args(args).exec();
    eprintln!("cannot run {}: {error}", program.display());
    std::process::exit(127);
}

#[cfg(not(unix))]
pub fn run_if_asked() {}

/// Reads past `std::io::stdin()`, whose buffer would swallow the program's input.
#[cfg(unix)]
fn told_to_go() -> bool {
    use std::os::fd::AsFd;

    let Ok(stdin) = std::io::stdin().as_fd().try_clone_to_owned() else { return false };
    let mut word = [0u8; GO.len()];
    std::fs::File::from(stdin).read_exact(&mut word).is_ok() && word == GO
}
