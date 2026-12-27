//! Workloads in scopes of their own, with the real `qccd` as the gate. What needs a user
//! systemd is skipped where there is none.

use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use qcc_daemon::Isolation;
use qcc_plugin_host::services::{
    OsProcesses, ProcessBackend, ProcessHandle, ProcessOutput, SpawnOptions,
};
use qcc_scope::Systemd;

const GATE: &str = env!("CARGO_BIN_EXE_qccd");

fn isolation(systemd: Systemd) -> Option<Isolation> {
    Some(Isolation { systemd, gate: GATE.into() })
}

fn user_systemd() -> Option<Systemd> {
    let systemd = Systemd::detect();
    if systemd.is_none() {
        eprintln!("skipped: no user systemd here");
    }
    systemd
}

struct Running {
    process: Box<dyn ProcessHandle>,
    output: Receiver<ProcessOutput>,
}

impl Running {
    fn start(isolation: Option<Isolation>, script: &str) -> Self {
        let (tx, output) = std::sync::mpsc::channel();
        let options = SpawnOptions {
            program: "sh".into(),
            args: vec!["-c".into(), script.into(), "sh".into(), "two words".into()],
            env: vec![("QCC_TEST".into(), "yes".into())],
            cwd: Some("/".into()),
            workload: Some("thr_test".into()),
        };
        let process = OsProcesses::new(Default::default(), isolation)
            .spawn(options, Arc::new(move |output| drop(tx.send(output))))
            .unwrap();
        Self { process, output }
    }

    fn next(&self) -> ProcessOutput {
        self.output.recv_timeout(Duration::from_secs(20)).expect("the process went silent")
    }

    /// The next line of stdout; the scripts write one at a time.
    fn line(&self) -> String {
        match self.next() {
            ProcessOutput::Stdout(data) => String::from_utf8(data).unwrap().trim().to_owned(),
            other => panic!("not a line: {other:?}"),
        }
    }

    /// Everything it still says, and how it ended.
    fn finish(self) -> (String, String, ProcessOutput) {
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        loop {
            match self.next() {
                ProcessOutput::Stdout(data) => stdout.extend(data),
                ProcessOutput::Stderr(data) => stderr.extend(data),
                end => {
                    let text = |bytes| String::from_utf8(bytes).unwrap();
                    return (text(stdout), text(stderr), end);
                }
            }
        }
    }
}

const REPORT: &str = r#"read line; echo "$line/$1/$0"; pwd; env | sort; echo oops >&2; exit 3"#;

fn report(isolation: Option<Isolation>) -> (String, String, ProcessOutput) {
    let mut running = Running::start(isolation, REPORT);
    // At once, while the gate may still be waiting: its word must not eat the input.
    running.process.write_stdin(b"hello\n").unwrap();
    running.finish()
}

#[test]
fn a_scope_changes_nothing_the_program_sees() {
    let Some(systemd) = user_systemd() else { return };
    let plain = report(None);
    assert!(plain.0.starts_with("hello/two words/sh\n/\n"), "{}", plain.0);
    assert_eq!(plain.2, ProcessOutput::Exit { code: Some(3), out_of_memory: false });
    assert_eq!(report(isolation(systemd)), plain);
}

#[test]
fn two_workloads_do_not_share_a_cgroup() {
    let Some(systemd) = user_systemd() else { return };
    let script = "cat /proc/self/cgroup; read wait";
    let sessions: Vec<Running> =
        (0..2).map(|_| Running::start(isolation(systemd.clone()), script)).collect();
    let cgroups: Vec<String> = sessions.iter().map(Running::line).collect();
    let own = std::fs::read_to_string("/proc/self/cgroup").unwrap();
    for cgroup in &cgroups {
        assert!(cgroup.contains("/app-qcc.slice/qcc-sh-thr_test-"), "{cgroup}");
        assert_ne!(cgroup, own.trim());
    }
    assert_ne!(cgroups[0], cgroups[1]);
}

#[test]
fn a_workload_runs_without_a_scope_when_systemd_does_not_answer() {
    // Looks like a user systemd, but nobody listens.
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("systemd")).unwrap();
    std::fs::write(dir.path().join("systemd/private"), "").unwrap();
    std::fs::write(dir.path().join("bus"), "").unwrap();
    let Some(systemd) = Systemd::at(dir.path().to_path_buf()) else {
        eprintln!("skipped: no busctl here");
        return;
    };
    assert_eq!(report(isolation(systemd.clone())), report(None));

    let gone = Isolation { systemd, gate: PathBuf::from("/nonexistent/qccd") };
    assert_eq!(report(Some(gone)), report(None));
}

#[test]
fn a_program_that_does_not_start_says_so() {
    let output = Command::new(GATE)
        .args([qcc_scope::gate::ARG, "/nonexistent/agent"])
        .stdin(std::fs::File::open("/dev/null").unwrap())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1), "nobody told it to go");
    assert!(output.stderr.is_empty());

    let script = format!("echo | {GATE} {} /nonexistent/agent", qcc_scope::gate::ARG);
    let output = Command::new("sh").args(["-c", &script]).output().unwrap();
    assert_eq!(output.status.code(), Some(127));
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.starts_with("cannot run /nonexistent/agent: "), "{stderr}");
}

#[test]
fn a_program_started_with_stdio_only_gets_no_other_files() {
    let script = |helper: &str| {
        format!(
            "exec 7</dev/null; echo in | {helper} sh -c 'cat; test -e /dev/fd/7 && echo leaked; true'"
        )
    };
    let output = |script: String| {
        let output = Command::new("bash").args(["-c", &script]).output().unwrap();
        String::from_utf8(output.stdout).unwrap()
    };
    assert_eq!(output(script("")), "in\nleaked\n");
    assert_eq!(output(script(&format!("{GATE} {}", qcc_scope::stdio_only::ARG))), "in\n");
}

/// Memory runs out in one scope alone, by a limit set on it: the machine never notices.
fn limit(cgroup: &str) {
    let unit = cgroup.rsplit('/').next().unwrap();
    let limited = Command::new("systemctl")
        .args(["--user", "set-property", "--runtime", unit, "MemoryMax=50M", "MemorySwapMax=0"])
        .status()
        .unwrap();
    assert!(limited.success());
}

#[test]
#[ignore = "has the kernel's OOM killer kill a process; needs a user systemd with a journal"]
fn running_out_of_memory_ends_one_workload_and_is_reported() {
    let Some(systemd) = user_systemd() else { return };
    let script = "echo up; read wait; echo still here";
    let mut other = Running::start(isolation(systemd.clone()), script);
    assert_eq!(other.line(), "up");

    // `tail` keeps a line without an end in memory.
    let script = "cat /proc/self/cgroup; read go; exec tail -n 1 /dev/zero";
    let mut hungry = Running::start(isolation(systemd), script);
    limit(&hungry.line());
    hungry.process.write_stdin(b"go\n").unwrap();
    let (_, _, end) = hungry.finish();
    assert_eq!(end, ProcessOutput::Exit { code: None, out_of_memory: true });

    other.process.write_stdin(b"\n").unwrap();
    let (stdout, _, end) = other.finish();
    assert_eq!(stdout, "still here\n");
    assert_eq!(end, ProcessOutput::Exit { code: Some(0), out_of_memory: false });
}

#[test]
#[ignore = "has the kernel's OOM killer kill a process; needs a user systemd with a journal"]
fn a_workload_outlives_a_command_that_ran_out_of_memory() {
    let Some(systemd) = user_systemd() else { return };
    let script = "cat /proc/self/cgroup; read go; tail -n 1 /dev/zero 2>/dev/null; \
                  echo \"command: $?\"; read more; echo \"then $more\"";
    let mut session = Running::start(isolation(systemd), script);
    limit(&session.line());
    session.process.write_stdin(b"go\n").unwrap();
    assert_eq!(session.line(), "command: 137");
    session.process.write_stdin(b"on\n").unwrap();
    let (stdout, _, end) = session.finish();
    assert_eq!(stdout, "then on\n");
    assert_eq!(end, ProcessOutput::Exit { code: Some(0), out_of_memory: false });
}

/// A shell of a terminal is not told to go: its input is the user's from the first byte.
#[test]
fn a_launched_program_is_in_a_scope_of_its_own_and_takes_its_input_whole() {
    let launch = |runtime_dir: Option<std::ffi::OsString>| {
        let mut command = Command::new(GATE);
        command.args([qcc_scope::launch::ARG, "terminal", "sh", "-c"]);
        command.arg("cat; cat /proc/self/cgroup; echo $$; exit 3");
        command.env_remove("XDG_RUNTIME_DIR").envs(runtime_dir.map(|dir| ("XDG_RUNTIME_DIR", dir)));
        command.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped());
        let mut child = command.spawn().unwrap();
        std::io::Write::write_all(&mut child.stdin.take().unwrap(), b"typed\n").unwrap();
        let pid = child.id().to_string();
        let output = child.wait_with_output().unwrap();
        assert_eq!(output.status.code(), Some(3));
        let output = String::from_utf8(output.stdout).unwrap();
        assert!(output.starts_with("typed\n"), "{output}");
        assert!(output.ends_with(&format!("\n{pid}\n")), "the same process: {output}");
        (output, pid)
    };
    if !cfg!(target_os = "linux") {
        return;
    }
    let (output, _) = launch(None);
    assert!(!output.contains("qcc-sh-terminal"), "{output}");
    if user_systemd().is_some() {
        let (output, pid) = launch(std::env::var_os("XDG_RUNTIME_DIR"));
        assert!(output.contains(&format!("app-qcc.slice/qcc-sh-terminal-{pid}.scope")), "{output}");
    }
}
