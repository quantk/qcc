//! Control groups of their own for the daemon, the app and the agents' sessions.
//!
//! When memory runs out, systemd-oomd kills a whole cgroup, and a child process stays in
//! its parent's: a daemon started from a terminal would share one with the terminal, the
//! app and everything the agents build. Here each gets a transient scope from the user's
//! systemd instead. A scope only groups processes that already run: their parent, stdio,
//! environment, signals and exit codes stay as they are, and it disappears with its last
//! process.
//!
//! None of this is needed for qcc to work. Where there is no user systemd,
//! [`Systemd::detect`] says so after looking at a few files.

pub mod app;
pub mod gate;
pub mod launch;
pub mod stdio_only;

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Holds the scopes of all sessions, so that `systemctl --user set-property` can limit them
/// together. The dash makes it a child of `app.slice`, where desktops keep applications.
pub const SESSIONS_SLICE: &str = "app-qcc.slice";

/// `SD_MESSAGE_UNIT_OUT_OF_MEMORY` and `SD_MESSAGE_UNIT_OOMD_KILL` of `sd-messages.h`: the
/// kernel, or systemd-oomd, killed processes of a unit. The ids are stable.
const OOM_MESSAGES: [&str; 2] =
    ["fe6faa94e7774663a0da52717891d8ef", "d989611b15e44c9dbf31e3c81256e4ed"];

const CALL_TIMEOUT_SECS: u32 = 2;
/// A call that took this long means the manager is in trouble; it is not asked again.
const SLOW_CALL: Duration = Duration::from_secs(1);
/// systemd answers a request for a scope before the process is in it.
const MOVE_TIMEOUT: Duration = Duration::from_secs(1);
/// The journal hears of a kill a moment after the process is gone.
const JOURNAL_TRIES: u32 = 4;
const JOURNAL_RETRY: Duration = Duration::from_millis(100);

/// The user's systemd, reached through its own command line tools.
#[derive(Debug, Clone)]
pub struct Systemd {
    runtime_dir: PathBuf,
    busctl: PathBuf,
    journalctl: Option<PathBuf>,
}

/// The scope one session runs in.
#[derive(Debug, Clone)]
pub struct Scope {
    unit: String,
    journalctl: Option<PathBuf>,
}

impl Systemd {
    /// The user's systemd, when it runs and moving processes under it is safe.
    pub fn detect() -> Option<Self> {
        if !cfg!(target_os = "linux") {
            return None;
        }
        let systemd = Self::at(PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?))?;
        let cgroup = own_cgroup()?;
        let graphical = ["WAYLAND_DISPLAY", "XDG_SESSION_TYPE"].map(std::env::var_os);
        survives_logout(&cgroup, &graphical, lingers()).then_some(systemd)
    }

    /// The systemd of this `$XDG_RUNTIME_DIR`, when one runs there.
    pub fn at(runtime_dir: PathBuf) -> Option<Self> {
        if !runtime_dir.join("systemd/private").exists() || !runtime_dir.join("bus").exists() {
            return None;
        }
        Some(Self { runtime_dir, busctl: on_path("busctl")?, journalctl: on_path("journalctl") })
    }

    /// Move this process to a scope of its own, unless it already has a cgroup to itself
    /// (it was started as a service, by `systemd-run` or by a desktop that does the same).
    /// Call it before starting any child process.
    ///
    /// # Errors
    ///
    /// When systemd refused; the process goes on where it was.
    pub fn isolate_self(&self, name: &str, description: &str) -> Result<(), String> {
        self.isolate(&[std::process::id()], name, description)
    }

    /// The same for the processes of a program that has already started some; the first
    /// names the scope.
    ///
    /// # Errors
    ///
    /// When systemd refused; the processes go on where they were.
    pub fn isolate(&self, pids: &[u32], name: &str, description: &str) -> Result<(), String> {
        let Some(&main) = pids.first() else { return Ok(()) };
        if cgroup_of(main).is_some_and(|cgroup| alone_in(&cgroup, pids)) {
            return Ok(());
        }
        let unit = unit_name(&[name], main);
        // The daemon and the app are the last thing to give up when memory runs out.
        let optional = [
            Property::text("OOMPolicy", "continue"),
            Property::text("ManagedOOMPreference", "avoid"),
        ];
        self.start_scope(&unit, description, pids, &[], &optional, false)
    }

    /// Put a session's process in a scope of its own. What it starts from then on is
    /// there too.
    ///
    /// # Errors
    ///
    /// When systemd refused; the process goes on where it was.
    pub fn session_scope(&self, pid: u32, program: &str, label: &str) -> Result<Scope, String> {
        let program = Path::new(program).file_name().and_then(OsStr::to_str).unwrap_or("agent");
        let unit = unit_name(&["qcc", program, label], pid);
        let slice = [Property::text("Slice", SESSIONS_SLICE)];
        // By default a scope is stopped whole when the kernel kills one process in it: a
        // compiler that asked for too much would take the agent along.
        let optional = [Property::text("OOMPolicy", "continue")];
        let description = format!("qcc session: {program} ({label})");
        self.start_scope(&unit, &description, &[pid], &slice, &optional, true)?;
        Ok(Scope { unit, journalctl: self.journalctl.clone() })
    }

    /// `optional` properties are left out when this systemd does not know them.
    fn start_scope(
        &self,
        unit: &str,
        description: &str,
        pids: &[u32],
        required: &[Property],
        optional: &[Property],
        with_slice: bool,
    ) -> Result<(), String> {
        let mut base = vec![Property::text("Description", description), Property::pids(pids)];
        base.extend_from_slice(required);
        let full: Vec<Property> = base.iter().chain(optional).cloned().collect();
        let mut attempts = Vec::new();
        // Refused when another session has already made the slice.
        if with_slice && !self.slice_exists() {
            attempts.push(start_unit_args(unit, &full, Some(&slice_properties())));
        }
        attempts.push(start_unit_args(unit, &full, None));
        attempts.push(start_unit_args(unit, &base, None));

        let mut error = String::new();
        for args in attempts {
            let asked = Instant::now();
            match self.call(&args) {
                Ok(()) => {
                    return pids.first().map_or(Ok(()), |&pid| wait_until_moved(pid, unit));
                }
                Err(refusal) => error = refusal,
            }
            if asked.elapsed() >= SLOW_CALL {
                break;
            }
        }
        Err(error)
    }

    /// Whether the slice is there, as far as the cgroup tree tells.
    fn slice_exists(&self) -> bool {
        own_cgroup()
            .and_then(|cgroup| Some(cgroup_dir(user_manager(&cgroup)?)))
            .is_some_and(|manager| manager.join("app.slice").join(SESSIONS_SLICE).exists())
    }

    fn call(&self, args: &[String]) -> Result<(), String> {
        let output = Command::new(&self.busctl)
            .args(["--user", "--quiet"])
            .arg(format!("--timeout={CALL_TIMEOUT_SECS}"))
            .args(args)
            // The bus of the session may be another one, without systemd on it.
            .env(
                "DBUS_SESSION_BUS_ADDRESS",
                format!("unix:path={}", self.runtime_dir.join("bus").display()),
            )
            .env("XDG_RUNTIME_DIR", &self.runtime_dir)
            .stdin(Stdio::null())
            .output()
            .map_err(|error| format!("cannot run busctl: {error}"))?;
        if output.status.success() {
            return Ok(());
        }
        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
    }
}

impl Scope {
    pub fn unit(&self) -> &str {
        &self.unit
    }

    /// Whether processes of this scope were just killed because memory ran out. Ask once
    /// the session's process has died unexpectedly. False also when the journal cannot be
    /// read.
    ///
    /// The unit itself is no help: with `OOMPolicy=continue` it ends as a success and is
    /// forgotten at once.
    pub fn ran_out_of_memory(&self) -> bool {
        let Some(journalctl) = &self.journalctl else { return false };
        for attempt in 0..JOURNAL_TRIES {
            if attempt > 0 {
                std::thread::sleep(JOURNAL_RETRY);
            }
            let found = Command::new(journalctl)
                .args(journal_args(&self.unit))
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output();
            match found {
                Ok(output) if output.stdout.is_empty() => {}
                Ok(output) => return output.status.success(),
                Err(_) => return false,
            }
        }
        false
    }
}

fn journal_args(unit: &str) -> Vec<String> {
    // Recent entries only: an earlier kill, of a compiler the agent ran, did not end it.
    let mut args: Vec<String> =
        ["--quiet", "--no-pager", "--output=cat", "--since=-10s", "--lines=1"]
            .map(str::to_owned)
            .to_vec();
    args.push(format!("USER_UNIT={unit}"));
    args.extend(OOM_MESSAGES.map(|id| format!("MESSAGE_ID={id}")));
    args
}

/// A unit property in the words of `busctl`: name, signature, value.
#[derive(Debug, Clone)]
struct Property(Vec<String>);

impl Property {
    fn text(name: &str, value: &str) -> Self {
        Self([name, "s", value].map(str::to_owned).to_vec())
    }

    fn flag(name: &str, value: bool) -> Self {
        Self(vec![name.to_owned(), "b".to_owned(), value.to_string()])
    }

    fn pids(pids: &[u32]) -> Self {
        let mut words = vec!["PIDs".to_owned(), "au".to_owned(), pids.len().to_string()];
        words.extend(pids.iter().map(u32::to_string));
        Self(words)
    }
}

fn slice_properties() -> [Property; 3] {
    [
        Property::text("Description", "qcc sessions"),
        Property::flag("StopWhenUnneeded", true),
        // systemd-oomd, where it runs, then picks the one session that thrashes most. The
        // terminal's scope the sessions were moved out of often has the same setting.
        Property::text("ManagedOOMMemoryPressure", "kill"),
    ]
}

fn start_unit_args(unit: &str, properties: &[Property], slice: Option<&[Property]>) -> Vec<String> {
    let mut args: Vec<String> = [
        "call",
        "org.freedesktop.systemd1",
        "/org/freedesktop/systemd1",
        "org.freedesktop.systemd1.Manager",
        "StartTransientUnit",
        "ssa(sv)a(sa(sv))",
        unit,
        // A slice on its way out must not refuse the scope.
        "replace",
    ]
    .map(str::to_owned)
    .to_vec();
    push_properties(&mut args, properties);
    match slice {
        Some(slice) => {
            args.extend(["1".to_owned(), SESSIONS_SLICE.to_owned()]);
            push_properties(&mut args, slice);
        }
        None => args.push("0".to_owned()),
    }
    args
}

fn push_properties(args: &mut Vec<String>, properties: &[Property]) {
    args.push(properties.len().to_string());
    args.extend(properties.iter().flat_map(|property| property.0.iter().cloned()));
}

/// `<part>-<part>-<pid>.scope`, with what a unit name cannot hold replaced.
fn unit_name(parts: &[&str], pid: u32) -> String {
    let mut name = String::new();
    for part in parts {
        let safe = |c: char| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '\\') { c } else { '_' }
        };
        name.extend(part.chars().take(64).map(safe));
        name.push('-');
    }
    format!("{name}{pid}.scope")
}

fn wait_until_moved(pid: u32, unit: &str) -> Result<(), String> {
    let deadline = Instant::now() + MOVE_TIMEOUT;
    loop {
        let cgroup = std::fs::read_to_string(format!("/proc/{pid}/cgroup")).unwrap_or_default();
        if unified_cgroup(&cgroup).is_some_and(|path| path.ends_with(unit)) {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(format!("systemd did not move process {pid} to {unit}"));
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn own_cgroup() -> Option<String> {
    cgroup_of(std::process::id())
}

fn cgroup_of(pid: u32) -> Option<String> {
    let cgroup = std::fs::read_to_string(format!("/proc/{pid}/cgroup")).ok()?;
    unified_cgroup(&cgroup).map(str::to_owned)
}

/// The path in the unified hierarchy (cgroup v2); systemd-oomd knows no other.
fn unified_cgroup(proc_cgroup: &str) -> Option<&str> {
    proc_cgroup.lines().find_map(|line| line.strip_prefix("0::"))
}

fn cgroup_dir(cgroup: &str) -> PathBuf {
    Path::new("/sys/fs/cgroup").join(cgroup.trim_start_matches('/'))
}

/// The part of a cgroup path up to the user's service manager.
fn user_manager(cgroup: &str) -> Option<&str> {
    let start = cgroup.find("/user@")?;
    let end = cgroup[start + 1..].find('/').map_or(cgroup.len(), |at| start + 1 + at);
    Some(&cgroup[..end])
}

fn alone_in(cgroup: &str, pids: &[u32]) -> bool {
    std::fs::read_to_string(cgroup_dir(cgroup).join("cgroup.procs"))
        .is_ok_and(|procs| all_among(&procs, pids))
}

fn all_among(procs: &str, pids: &[u32]) -> bool {
    procs.lines().all(|line| line.trim().parse().is_ok_and(|pid| pids.contains(&pid)))
}

/// Whether what runs under the user's systemd lives as long as it would here.
///
/// The user's systemd stops when the last login ends. A process in the scope of a login
/// outlives that login by default, and someone who starts the daemon over SSH counts on it.
/// Without lingering it stays there. A desktop session is left to end what it started.
fn survives_logout(
    cgroup: &str,
    graphical: &[Option<std::ffi::OsString>; 2],
    lingers: bool,
) -> bool {
    let [wayland, session_type] = graphical;
    user_manager(cgroup).is_some()
        || lingers
        || wayland.is_some()
        || session_type.as_deref().is_some_and(|kind| kind == "x11" || kind == "wayland")
}

fn lingers() -> bool {
    std::env::var_os("USER")
        .is_some_and(|user| Path::new("/var/lib/systemd/linger").join(user).exists())
}

fn on_path(program: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|dir| dir.join(program)).find(|file| file.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_unified_cgroup() {
        assert_eq!(unified_cgroup("0::/user.slice/a.scope\n"), Some("/user.slice/a.scope"));
        let hybrid = "12:memory:/user.slice\n1:name=systemd:/x\n0::/user.slice/b.scope\n";
        assert_eq!(unified_cgroup(hybrid), Some("/user.slice/b.scope"));
        assert_eq!(unified_cgroup("4:memory:/docker/abc\n"), None);
    }

    #[test]
    fn finds_the_users_manager_in_a_path() {
        let scope = "/user.slice/user-1000.slice/user@1000.service/app.slice/x.scope";
        let manager = "/user.slice/user-1000.slice/user@1000.service";
        assert_eq!(user_manager(scope), Some(manager));
        assert_eq!(user_manager(manager), Some(manager));
        assert_eq!(user_manager("/user.slice/user-1000.slice/session-2.scope"), None);
    }

    #[test]
    fn a_login_without_lingering_keeps_its_processes() {
        let login = "/user.slice/user-1000.slice/session-2.scope";
        let ssh = [None, Some("tty".into())];
        let desktop = [None, Some("wayland".into())];
        assert!(!survives_logout(login, &ssh, false));
        assert!(survives_logout(login, &ssh, true));
        assert!(survives_logout(login, &desktop, false));
        assert!(survives_logout("/user.slice/user@1000.service/app.slice/t.scope", &ssh, false));
    }

    #[test]
    fn a_cgroup_shared_with_a_stranger_is_left() {
        assert!(all_among("7\n8\n", &[7, 8, 9]));
        assert!(!all_among("7\n8\n100\n", &[7, 8, 9]));
    }

    #[test]
    fn unit_names_say_what_runs() {
        // An escape of systemd's, as in the names Chromium gives.
        assert_eq!(unit_name(&[r"app-qcc\x2ddesktop"], 7), r"app-qcc\x2ddesktop-7.scope");
        assert_eq!(unit_name(&["qcc", "claude", "thr_01"], 7), "qcc-claude-thr_01-7.scope");
        assert_eq!(unit_name(&["qcc", "my agent", "a/б"], 7), "qcc-my_agent-a__-7.scope");
        assert!(unit_name(&["qcc", &"x".repeat(500), &"y".repeat(500)], 7).len() < 200);
    }

    #[test]
    fn a_request_counts_its_properties() {
        let args = start_unit_args("a.scope", &[Property::pids(&[7])], Some(&slice_properties()));
        assert_eq!(
            args[6..].join(" "),
            "a.scope replace 1 PIDs au 1 7 1 app-qcc.slice 3 Description s qcc sessions \
             StopWhenUnneeded b true ManagedOOMMemoryPressure s kill"
        );
        let alone = start_unit_args("a.scope", &[Property::text("Slice", "s.slice")], None);
        assert_eq!(alone[6..].join(" "), "a.scope replace 1 Slice s s.slice 0");
    }

    #[test]
    fn without_a_user_systemd_there_is_nothing_to_ask() {
        let dir = tempfile::tempdir().unwrap();
        assert!(Systemd::at(dir.path().to_path_buf()).is_none());
        assert!(Systemd::at(dir.path().join("missing")).is_none());
    }

    #[test]
    fn a_refusal_is_an_error_and_not_a_wait() {
        let dir = tempfile::tempdir().unwrap();
        let systemd = Systemd {
            runtime_dir: dir.path().to_path_buf(),
            busctl: "/nonexistent/busctl".into(),
            journalctl: None,
        };
        let asked = Instant::now();
        assert!(systemd.session_scope(std::process::id(), "agent", "thr_1").is_err());
        assert!(asked.elapsed() < SLOW_CALL);
        assert!(!Scope { unit: "a.scope".into(), journalctl: None }.ran_out_of_memory());
    }
}
