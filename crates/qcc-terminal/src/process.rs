//! The processes of a terminal's session.

#[cfg(not(target_os = "linux"))]
use rustix::process::kill_process_group;
use rustix::process::{Pid, Signal, kill_process};

/// Name of the program a process group runs, as `ps` would show it.
pub(crate) fn name(pid: Pid) -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        let comm = std::fs::read_to_string(format!("/proc/{}/comm", pid.as_raw_nonzero())).ok()?;
        Some(comm.trim_end().to_owned())
    }
    #[cfg(not(target_os = "linux"))]
    {
        let id = pid.as_raw_nonzero().to_string();
        let output =
            std::process::Command::new("ps").args(["-o", "comm=", "-p", &id]).output().ok()?;
        let path = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        let name = path.rsplit('/').next().unwrap_or_default().to_owned();
        (!name.is_empty()).then_some(name)
    }
}

/// The processes of the session `leader` began, whatever group they are in.
#[cfg(target_os = "linux")]
fn members(leader: Pid) -> Vec<Pid> {
    let Ok(processes) = std::fs::read_dir("/proc") else { return Vec::new() };
    let session = leader.as_raw_nonzero().get();
    processes
        .filter_map(|entry| {
            let pid: i32 = entry.ok()?.file_name().to_str()?.parse().ok()?;
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
            // The name in parentheses may have anything in it. State, parent, group and
            // session follow it.
            let mut fields = stat[stat.rfind(')')? + 1..].split_whitespace();
            let zombie = matches!(fields.next()?, "Z" | "X");
            let member = fields.nth(2)?.parse() == Ok(session);
            (member && !zombie).then(|| Pid::from_raw(pid)).flatten()
        })
        .collect()
}

/// Signal the whole session. False when no one is left in it.
#[cfg(target_os = "linux")]
pub(crate) fn signal_session(leader: Pid, _foreground: Option<Pid>, signal: Signal) -> bool {
    let members = members(leader);
    for &pid in &members {
        let _ = kill_process(pid, signal);
        // One that is stopped would not hear it.
        let _ = kill_process(pid, Signal::CONT);
    }
    !members.is_empty()
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn signal_session(leader: Pid, foreground: Option<Pid>, signal: Signal) -> bool {
    let mut any = false;
    for group in [Some(leader), foreground].into_iter().flatten() {
        any |= kill_process_group(group, signal).is_ok();
        let _ = kill_process_group(group, Signal::CONT);
    }
    let _ = kill_process(leader, signal);
    any
}
