use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use qcc_terminal::{
    Claim, Emulator, End, Integration, Library, Look, Refusal, Session, Shell, Size, Start, Status,
    Typed, ViewEvent,
};

const SIZE: Size = Size { cols: 80, rows: 24 };
const SOON: Duration = Duration::from_secs(20);

fn library() -> Library {
    static LIBRARY: OnceLock<Library> = OnceLock::new();
    LIBRARY.get_or_init(|| Library::load(None).expect("the library compiles")).clone()
}

struct Terminal {
    session: Session,
    status: Arc<Mutex<Status>>,
    home: tempfile::TempDir,
}

impl Terminal {
    async fn start(shell: &Path) -> Self {
        let home = tempfile::tempdir().unwrap();
        // Without it zsh greets a new user with questions.
        std::fs::write(home.path().join(".zshrc"), "PS1='$ '\n").unwrap();
        Self::start_at(shell, home).await
    }

    async fn start_at(shell: &Path, home: tempfile::TempDir) -> Self {
        let scripts = home.path().join("scripts");
        let mut env: Vec<(OsString, OsString)> = [("TERM", "xterm-256color"), ("LANG", "C.UTF-8")]
            .map(|(name, value)| (name.into(), value.into()))
            .to_vec();
        env.push(("PATH".into(), std::env::var_os("PATH").unwrap()));
        env.push(("HOME".into(), home.path().into()));
        let start = Start {
            shell: Shell { program: shell.to_owned() },
            integration: Some(Integration::install(scripts).unwrap()),
            launcher: Vec::new(),
            cwd: home.path().to_owned(),
            env,
            size: SIZE,
            look: Look::default(),
        };
        let status = Arc::new(Mutex::new(Status::default()));
        let session = Session::start(library(), start, {
            let status = status.clone();
            move |new| *status.lock().unwrap() = new.clone()
        });
        Self { session: session.await.unwrap(), status, home }
    }

    async fn run(&self, command: &str) -> (End, String) {
        let report = self.session.run(command.to_owned(), 200, SOON).await.unwrap();
        (report.end, report.output.text)
    }

    async fn input(&self, text: &str) {
        self.session.input(text.as_bytes().to_vec()).await.unwrap();
    }

    fn watch(&self, view: u64) -> Watcher {
        let (sender, events) = channel();
        self.session.attach(view, move |event| {
            let _ = sender.send(event);
        });
        Watcher { session: self.session.clone(), view, events, offset: 0, screen: None }
    }

    async fn until(&self, what: &str, status: impl Fn(&Status) -> bool) {
        let start = Instant::now();
        while !status(&self.status.lock().unwrap()) {
            assert!(start.elapsed() < SOON, "{what}: {:?}", self.status.lock().unwrap());
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
}

/// A window: it draws what it is sent and checks that nothing is missing.
struct Watcher {
    session: Session,
    view: u64,
    events: Receiver<ViewEvent>,
    offset: u64,
    screen: Option<Emulator>,
}

impl Watcher {
    fn take(&mut self, event: ViewEvent) {
        match event {
            ViewEvent::Snapshot { offset, size, data } => {
                let mut screen = Emulator::new(&library(), size, 10_000, Look::default()).unwrap();
                screen.write(&data);
                self.screen = Some(screen);
                self.offset = offset;
            }
            ViewEvent::Output { offset, data } => {
                assert_eq!(self.offset + data.len() as u64, offset, "a gap or a repetition");
                self.screen.as_mut().expect("a snapshot comes first").write(&data);
                self.offset = offset;
            }
            ViewEvent::Resized { offset, size, .. } => {
                assert_eq!(self.offset, offset, "resized out of turn");
                self.screen.as_mut().expect("a snapshot comes first").resize(size);
            }
        }
    }

    /// Read and confirm until the screen has the text.
    async fn read_until(&mut self, text: &str) {
        let start = Instant::now();
        while !self.screen.as_mut().is_some_and(|screen| screen.text().contains(text)) {
            assert!(start.elapsed() < SOON, "no {text:?} on {:?}", self.text());
            while let Ok(event) = self.events.try_recv() {
                self.take(event);
            }
            self.session.ack(self.view, self.offset);
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    }

    fn text(&mut self) -> String {
        self.screen.as_mut().map(Emulator::text).unwrap_or_default()
    }

    fn waiting(&self) -> Vec<ViewEvent> {
        self.events.try_iter().collect()
    }
}

fn found(program: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|dir| dir.join(program)).find(|file| file.is_file())
}

/// bash is on every machine that builds qcc; the others are tried where they are.
fn shells() -> Vec<PathBuf> {
    let shells: Vec<PathBuf> =
        ["bash", "zsh", "fish", "dash", "sh"].into_iter().filter_map(found).collect();
    assert!(!shells.is_empty());
    shells
}

async fn bash() -> Terminal {
    Terminal::start(&found("bash").expect("bash is there")).await
}

#[tokio::test]
async fn run_returns_the_output_and_the_code() {
    for shell in shells() {
        let terminal = Terminal::start(&shell).await;
        let shell = shell.display();
        let ran = |code, text: &str| (End::Finished { code: Some(code) }, text.to_owned());
        assert_eq!(
            terminal.run("echo one; echo 'it is two'").await,
            ran(0, "one\nit is two"),
            "{shell}"
        );
        assert_eq!(terminal.run("sh -c 'exit 42'").await, ran(42, ""), "{shell}");
        assert_eq!(terminal.run("printf 'no newline'").await, ran(0, "no newline"), "{shell}");
        assert_eq!(terminal.run("echo a\necho b").await, ran(0, "a\nb"), "{shell}");
        assert_eq!(terminal.run("cd /; pwd").await, ran(0, "/"), "{shell}");
        let (end, text) = terminal.run("env").await;
        assert_eq!(end, End::Finished { code: Some(0) });
        assert!(!text.contains("QCC_TERMINAL"), "{shell}: {text}");
        assert!(!text.contains("ZDOTDIR"), "{shell}: {text}");
        terminal.session.close().await;
    }
}

#[tokio::test]
async fn a_line_the_shell_cannot_read_ends_with_its_error() {
    let terminal = bash().await;
    let (end, text) = terminal.run("echo )").await;
    assert_eq!(end, End::Finished { code: Some(2) });
    assert!(text.contains("syntax error"), "{text}");
}

#[tokio::test]
async fn startup_files_of_a_login_shell_are_read() {
    for shell in shells() {
        let name = shell.file_name().unwrap().to_str().unwrap();
        let home = tempfile::tempdir().unwrap();
        for file in [".bash_profile", ".zprofile", ".zshrc", ".profile"] {
            let line = format!("export FROM_{}=yes\n", file[1..].to_uppercase());
            std::fs::write(home.path().join(file), line).unwrap();
        }
        std::fs::create_dir_all(home.path().join(".config/fish")).unwrap();
        std::fs::write(
            home.path().join(".config/fish/config.fish"),
            "status is-login; and set -gx FROM_FISH yes\n",
        )
        .unwrap();
        let expected: &[&str] = match name {
            "bash" => &["FROM_BASH_PROFILE"],
            "zsh" => &["FROM_ZPROFILE", "FROM_ZSHRC"],
            "fish" => &["FROM_FISH"],
            _ => &["FROM_PROFILE"],
        };
        let terminal = Terminal::start_at(&shell, home).await;
        let (_, text) = terminal.run("env").await;
        for expected in expected {
            assert!(text.contains(expected), "{name}: {text}");
        }
    }
}

#[tokio::test]
async fn a_busy_shell_and_a_half_typed_line_refuse_a_command() {
    let terminal = bash().await;
    terminal.run("true").await;
    let run = || terminal.session.run("echo hi".to_owned(), 10, SOON);
    terminal.input("rm -r").await;
    assert_eq!(run().await, Err(Refusal::HalfTyped));
    terminal.input("\x15").await;
    terminal.input("sleep 100\r").await;
    terminal.until("sleep runs", |status| status.running.as_deref() == Some("sleep")).await;
    assert!(!terminal.status.lock().unwrap().by_agent);
    assert_eq!(run().await, Err(Refusal::Busy("sleep".to_owned())));
    terminal.session.type_in(vec![Typed::Key("Ctrl+C".parse().unwrap())]).await.unwrap();
    terminal.until("the prompt", |status| status.running.is_none()).await;
    assert_eq!(run().await.unwrap().output.text, "hi");
}

#[tokio::test]
async fn a_command_that_goes_on_can_be_waited_for() {
    let terminal = bash().await;
    let session = &terminal.session;
    let command = "echo begun; read line; echo got $line; sh -c 'exit 3'";
    let report = session.run(command.to_owned(), 10, Duration::from_secs(1)).await.unwrap();
    assert_eq!((report.end, report.output.text.as_str()), (End::TimedOut, "begun"));
    assert!(terminal.status.lock().unwrap().by_agent);
    let begun = session.wait(Some("begun".to_owned()), 10, SOON).await.unwrap();
    assert_eq!(begun.end, End::Found);
    let waiting = tokio::spawn({
        let session = session.clone();
        async move { session.wait(None, 10, SOON).await.unwrap() }
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!waiting.is_finished());
    session
        .type_in(vec![Typed::Text("this".to_owned()), Typed::Key("Enter".parse().unwrap())])
        .await
        .unwrap();
    let report = waiting.await.unwrap();
    assert_eq!(report.end, End::Finished { code: Some(3) });
    assert_eq!(report.output.text, "begun\nthis\ngot this");
}

#[tokio::test]
async fn waiting_for_a_text_does_not_find_the_command_itself() {
    let terminal = bash().await;
    let session = &terminal.session;
    session.start_command("sleep 0.5; echo rea''dy; sleep 100".to_owned()).await.unwrap();
    let report = session.wait(Some("ready".to_owned()), 10, SOON).await.unwrap();
    assert_eq!((report.end, report.output.text.as_str()), (End::Found, "ready"));
    let report = session.wait(Some("never".to_owned()), 10, Duration::from_millis(300)).await;
    assert_eq!(report.unwrap().end, End::TimedOut);
    session.type_in(vec![Typed::Key("Ctrl+C".parse().unwrap())]).await.unwrap();
    let report = session.wait(Some("never".to_owned()), 10, SOON).await.unwrap();
    assert!(matches!(report.end, End::Finished { .. }), "{report:?}");
}

#[tokio::test]
async fn a_command_is_not_typed_before_the_shell_edits_the_line() {
    // As powerlevel10k does: it turns bracketed paste on for a first prompt of its own, and the
    // real one takes its time.
    let slow = "PS1='$ '; printf '\\e[?2004h'\n";
    let startup = [
        ("zsh", ".zshrc", format!("{slow}slow() {{ sleep 0.6 }}; precmd_functions+=(slow)\n")),
        ("bash", ".bash_profile", format!("{slow}PROMPT_COMMAND='sleep 0.6'\n")),
        (
            "fish",
            ".config/fish/config.fish",
            "function fish_prompt; sleep 0.6; echo '$ '; end\n".to_owned(),
        ),
    ];
    for (shell, file, script) in startup {
        let Some(program) = found(shell) else { continue };
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, script).unwrap();
        let terminal = Terminal::start_at(&program, home).await;
        terminal.session.start_command("echo fi''rst".to_owned()).await.unwrap();
        let report = terminal.session.wait(Some("first".into()), 50, SOON).await.unwrap();
        assert_eq!(report.end, End::Found, "{shell}: {}", report.output.text);
        let report = terminal.session.wait(None, 50, SOON).await.unwrap();
        assert_eq!(report.end, End::Finished { code: Some(0) }, "{shell}");
        // At once, while the shell is still busy with its next prompt.
        assert_eq!(terminal.run("echo sec''ond").await.1, "second", "{shell}");

        let screen = terminal.session.text(100).await.unwrap().text;
        assert!(!screen.contains("200~"), "{shell}: {screen}");
        assert_eq!(screen.matches("echo fi''rst").count(), 1, "{shell}: {screen}");
        assert_eq!(screen.matches("echo sec''ond").count(), 1, "{shell}: {screen}");
    }
}

#[tokio::test]
async fn a_line_typed_ahead_counts_as_about_to_run() {
    for shell in shells() {
        let terminal = Terminal::start(&shell).await;
        terminal.input("sleep 0.2; echo fi''rst\r").await;
        let report = terminal.session.wait(Some("first".into()), 50, SOON).await.unwrap();
        assert_eq!(report.end, End::Found, "{}: {}", shell.display(), report.output.text);
        if !["bash", "zsh", "fish"].iter().any(|told| shell.ends_with(told)) {
            continue; // Such a shell does not say when it is at its prompt.
        }
        terminal.input("timeout 0.5 sleep 9\r").await;
        let runs = |status: &Status| status.running.as_deref() == Some("timeout");
        terminal.until("it runs", runs).await;
        terminal.input("echo sec''ond\r").await;
        let report = terminal.session.wait(Some("second".into()), 50, SOON).await.unwrap();
        assert_eq!(report.end, End::Found, "{}: {}", shell.display(), report.output.text);
    }
}

#[tokio::test]
async fn viewers_join_a_running_program_without_a_gap() {
    let terminal = bash().await;
    let mut watchers = vec![terminal.watch(0)];
    let command = "for i in $(seq 40000); do echo line $i; done; echo the end";
    terminal.input(&format!("{command}\r")).await;
    for view in 1..5 {
        tokio::time::sleep(Duration::from_millis(20)).await;
        watchers.push(terminal.watch(view));
    }
    for watcher in &mut watchers {
        watcher.read_until("\nthe end\n").await;
    }
    let text = terminal.session.text(20_000).await.unwrap().text;
    for watcher in &mut watchers {
        assert_eq!(watcher.text().trim_end(), text);
    }
}

#[tokio::test]
async fn a_viewer_joins_a_full_screen_program() {
    let terminal = bash().await;
    terminal.run("echo before").await;
    terminal.input("printf '\\033[?1049h\\033[Hfull screen'; read; printf '\\033[?1049l'\r").await;
    let mut early = terminal.watch(1);
    early.read_until("full screen").await;
    let mut late = terminal.watch(2);
    late.read_until("full screen").await;
    assert!(!late.text().contains("before"));
    terminal.input("\r").await;
    for watcher in [&mut early, &mut late] {
        watcher.read_until("echo before\nbefore\n").await;
    }
}

#[tokio::test]
async fn a_viewer_that_reads_nothing_holds_nothing_up() {
    let terminal = bash().await;
    let deaf = terminal.watch(1);
    terminal.input("yes | head -c 50000000; echo the end\r").await;
    let start = Instant::now();
    let report = terminal.session.wait(Some("\nthe end".to_owned()), 1, SOON).await.unwrap();
    assert_ne!(report.end, End::TimedOut, "after {:?}", start.elapsed());

    let sent: usize = deaf
        .waiting()
        .iter()
        .map(|event| match event {
            ViewEvent::Snapshot { data, .. } | ViewEvent::Output { data, .. } => data.len(),
            ViewEvent::Resized { .. } => 0,
        })
        .sum();
    assert!(sent < 1 << 20, "{sent} bytes wait for a viewer that reads nothing");
}

#[tokio::test]
async fn a_viewer_that_fell_behind_gets_a_new_snapshot() {
    let terminal = bash().await;
    let mut slow = terminal.watch(1);
    terminal.input("yes | head -c 5000000; echo the end\r").await;
    terminal.session.wait(None, 1, SOON).await.unwrap();
    let events = slow.waiting();
    let last = events.iter().rev().find_map(|event| match event {
        ViewEvent::Output { offset, .. } | ViewEvent::Snapshot { offset, .. } => Some(*offset),
        ViewEvent::Resized { .. } => None,
    });
    for event in events {
        slow.take(event);
    }
    assert!(!slow.text().contains("\nthe end"));
    terminal.session.ack(1, last.unwrap());
    slow.read_until("\nthe end\n").await;
    let text = terminal.session.text(20_000).await.unwrap().text;
    assert_eq!(slow.text().trim_end(), text);
}

#[tokio::test]
async fn a_program_that_never_stops_can_be_stopped() {
    let terminal = bash().await;
    let mut watcher = terminal.watch(1);
    terminal.input("yes\r").await;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(1) {
        while let Ok(event) = watcher.events.try_recv() {
            watcher.take(event);
        }
        terminal.session.ack(1, watcher.offset);
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(watcher.offset > 1 << 20, "only {} bytes were read", watcher.offset);
    terminal.input("\x03").await;
    let report = terminal.session.wait(None, 1, SOON).await.unwrap();
    assert_eq!(report.end, End::Finished { code: Some(130) });
}

#[tokio::test]
async fn the_size_is_of_the_viewer_the_user_works_in() {
    let terminal = bash().await;
    let size = |cols, rows| Size { cols, rows };
    let mut first = terminal.watch(1);
    terminal.watch(2);
    terminal.session.resize(1, size(100, 30), Claim::IfFree);
    terminal.session.resize(2, size(50, 10), Claim::IfFree);
    assert_eq!(terminal.run("stty size").await.1, "30 100");
    terminal.session.resize(2, size(50, 10), Claim::Take);
    assert_eq!(terminal.run("stty size").await.1, "10 50");
    terminal.session.resize(1, size(90, 30), Claim::IfFree);
    assert_eq!(terminal.run("stty size").await.1, "10 50");
    first.read_until("10 50\n").await;
    assert_eq!(first.screen.as_ref().unwrap().size(), size(50, 10));
    terminal.session.detach(2);
    terminal.session.resize(1, size(90, 30), Claim::IfFree);
    assert_eq!(terminal.run("stty size").await.1, "30 90");
}

#[tokio::test]
async fn closing_ends_everything_that_runs() {
    let terminal = bash().await;
    let pids = terminal.home.path().join("pids");
    let script = format!(
        "trap '' HUP; echo $$ >> {0}; (sleep 300 & echo $! >> {0}; wait) & sleep 300",
        pids.display()
    );
    std::fs::write(terminal.home.path().join("stubborn"), script).unwrap();
    terminal.input("sh ./stubborn & sh ./stubborn\r").await;
    let started = || std::fs::read_to_string(&pids).unwrap_or_default();
    let start = Instant::now();
    while started().lines().count() < 4 {
        assert!(start.elapsed() < SOON);
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let start = Instant::now();
    terminal.session.close().await;
    assert!(start.elapsed() < Duration::from_secs(4), "it took {:?}", start.elapsed());
    for pid in started().lines() {
        assert!(!is_running(pid), "{pid} is still there");
    }
    assert_eq!(terminal.session.text(1).await, Err(Refusal::Gone));
}

fn is_running(pid: &str) -> bool {
    let output = std::process::Command::new("ps").args(["-o", "stat=", "-p", pid]).output();
    let state = String::from_utf8(output.expect("ps runs").stdout).unwrap();
    !state.trim().is_empty() && !state.starts_with('Z')
}

#[tokio::test]
async fn an_ended_shell_leaves_its_screen() {
    let terminal = bash().await;
    let waiting = terminal.session.run("echo goodbye; exit 7".to_owned(), 10, SOON).await.unwrap();
    assert!(matches!(waiting.end, End::Exited(exit) if exit.code == Some(7)), "{waiting:?}");
    terminal.until("the end", |status| status.exited.is_some()).await;
    terminal.watch(1).read_until("goodbye").await;
    let run = terminal.session.run("echo".to_owned(), 1, SOON).await;
    assert_eq!(run, Err(Refusal::Gone));
}

#[tokio::test]
async fn programs_get_their_answers_from_the_terminal() {
    let terminal = bash().await;
    let ask = r"stty raw -echo; printf '\033[6n'; IFS= read -rd R answer; stty sane; printf '%q\n' \
                "
    .trim_end()
    .trim_end_matches('\\')
    .to_owned() + "\"$answer\"";
    let (end, text) = terminal.run(&ask).await;
    assert_eq!(end, End::Finished { code: Some(0) });
    assert!(text.contains(r"$'\E["), "{text}");
}

#[tokio::test]
async fn the_echo_of_a_key_does_not_wait() {
    let terminal = bash().await;
    terminal.run("true").await;
    let mut watcher = terminal.watch(1);
    watcher.read_until("true").await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    watcher.waiting();
    let mut times = Vec::new();
    for _ in 0..50 {
        let start = Instant::now();
        terminal.input("x").await;
        watcher.events.recv_timeout(SOON).unwrap();
        times.push(start.elapsed());
        tokio::time::sleep(Duration::from_millis(10)).await;
        watcher.waiting();
    }
    times.sort();
    println!("echo: median {:?}, the longest {:?}", times[25], times[49]);
    assert!(times[25] < Duration::from_millis(4), "{times:?}");
}
