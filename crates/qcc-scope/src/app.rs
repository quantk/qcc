//! A scope for the desktop app, asked for through the daemon's binary: the app is not a Rust
//! program, and by the time its own code runs it already has child processes, which must be
//! moved along with it.

use crate::Systemd;

/// The first argument that turns the daemon's binary into this helper; the name of the scope
/// and the app's processes, its main one first, follow.
pub const ARG: &str = "--isolate-app";

/// Move the processes named on the command line and exit. Returns when this process was not
/// started for that. Call it first thing in `main`.
pub fn run_if_asked() {
    let mut args = std::env::args().skip(1);
    if args.next().is_none_or(|arg| arg != ARG) {
        return;
    }
    let Some(name) = args.next() else { std::process::exit(2) };
    let Ok(pids) = args.map(|pid| pid.parse()).collect::<Result<Vec<u32>, _>>() else {
        std::process::exit(2)
    };
    if let Some(systemd) = Systemd::detect()
        && let Err(error) = systemd.isolate(&pids, &name, "qcc")
    {
        eprintln!("the app stays in the cgroup it was started in: {error}");
        std::process::exit(1);
    }
    std::process::exit(0);
}
