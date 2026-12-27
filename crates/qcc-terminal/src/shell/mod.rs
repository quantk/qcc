//! Which shell to start, with what environment, and how it tells us of its commands.

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};

/// A variable in which the integration scripts find the secret of their marks. They take
/// it out of the environment before anything else is started.
const MARK_ENV: &str = "QCC_TERMINAL_MARK";
const ZDOTDIR_ENV: &str = "QCC_TERMINAL_ZDOTDIR";

const BASH: &str = include_str!("integration.bash");
const ZSH: &str = include_str!("integration.zsh");
const FISH: &str = include_str!("integration.fish");

/// The scripts by which bash, zsh and fish report where a command begins and ends.
#[derive(Debug, Clone)]
pub struct Integration {
    dir: PathBuf,
}

impl Integration {
    /// Write the scripts to a directory.
    ///
    /// # Errors
    ///
    /// When it cannot be written.
    pub fn install(dir: PathBuf) -> io::Result<Self> {
        let zsh = dir.join("zsh");
        std::fs::create_dir_all(&zsh)?;
        for (path, script) in [
            (dir.join("integration.bash"), BASH),
            (zsh.join(".zshenv"), ZSH),
            (dir.join("integration.fish"), FISH),
        ] {
            // Shells that are starting now may be reading it.
            if std::fs::read_to_string(&path).is_ok_and(|there| there == script) {
                continue;
            }
            let new = path.with_extension("new");
            std::fs::write(&new, script)?;
            std::fs::rename(&new, &path)?;
        }
        Ok(Self { dir })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Bash,
    Zsh,
    Fish,
    /// Any other that reads the language of `sh`.
    Posix,
    Unknown,
}

impl Kind {
    pub(crate) fn of(program: &str) -> Self {
        match program.trim_start_matches('-') {
            "bash" => Self::Bash,
            "zsh" => Self::Zsh,
            "fish" => Self::Fish,
            "sh" | "dash" | "ash" | "busybox" | "ksh" | "ksh93" | "mksh" | "oksh" | "yash" => {
                Self::Posix
            }
            _ => Self::Unknown,
        }
    }

    pub(crate) fn has_integration(self) -> bool {
        matches!(self, Self::Bash | Self::Zsh | Self::Fish)
    }

    /// A line that runs the command between two marks, for a shell without the
    /// integration.
    pub(crate) fn marked(self, command: &str, mark: &str) -> Option<String> {
        let (quoted, status) = match self {
            Self::Unknown => return None,
            Self::Fish => (command.replace('\\', "\\\\").replace('\'', "\\'"), "$status"),
            Self::Bash | Self::Zsh | Self::Posix => (command.replace('\'', "'\\''"), "\"$?\""),
        };
        let print = |tail: &str| format!("printf '\\033]7727;{mark};{tail}\\007'");
        let (start, end) = (print("C"), print("D;%s"));
        Some(format!("{start}; eval '{quoted}'; {end} {status}"))
    }
}

/// A shell to start and how.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shell {
    pub program: PathBuf,
}

impl Shell {
    /// The user's login shell.
    pub fn of_user() -> Self {
        let uid = rustix::process::getuid().as_raw();
        let passwd = std::fs::read_to_string("/etc/passwd").unwrap_or_default();
        let candidates = [
            login_shell(&passwd, uid).map(PathBuf::from),
            std::env::var_os("SHELL").map(PathBuf::from),
        ];
        let found = candidates.into_iter().flatten().find(|shell| shell.is_file());
        Self { program: found.unwrap_or_else(|| PathBuf::from("/bin/sh")) }
    }

    pub(crate) fn kind(&self) -> Kind {
        Kind::of(&self.name())
    }

    fn name(&self) -> String {
        self.program.file_name().unwrap_or_default().to_string_lossy().into_owned()
    }

    /// Arguments and additions to the environment.
    pub(crate) fn start(
        &self,
        integration: Option<&Integration>,
        mark: &str,
        env: &[(OsString, OsString)],
    ) -> (Vec<OsString>, Vec<(OsString, OsString)>) {
        let Some(integration) = integration.filter(|_| self.kind().has_integration()) else {
            return (vec!["-l".into()], Vec::new());
        };
        let mut added = vec![(MARK_ENV.into(), mark.into())];
        let args = match self.kind() {
            Kind::Bash => {
                vec!["--rcfile".into(), integration.dir.join("integration.bash").into()]
            }
            Kind::Fish => {
                let script = integration.dir.join("integration.fish");
                let script = script.to_string_lossy().replace('\\', "\\\\").replace('\'', "\\'");
                vec!["--login".into(), "--init-command".into(), format!("source '{script}'").into()]
            }
            _ => {
                if let Some((_, own)) = env.iter().find(|(name, _)| name == "ZDOTDIR") {
                    added.push((ZDOTDIR_ENV.into(), own.clone()));
                }
                added.push(("ZDOTDIR".into(), integration.dir.join("zsh").into()));
                vec!["-l".into()]
            }
        };
        (args, added)
    }
}

fn login_shell(passwd: &str, uid: u32) -> Option<&str> {
    passwd.lines().find_map(|line| {
        let fields: Vec<&str> = line.split(':').collect();
        let [_, _, id, _, _, _, shell] = fields[..] else { return None };
        (id.parse() == Ok(uid) && !shell.is_empty()).then_some(shell)
    })
}

/// Of the daemon's own environment, what a shell of the user's must not see.
const LEFT_OUT: &[&str] = &[
    // Of Electron, Chromium, an AppImage and the launcher; the daemon outlives the window
    // that started it (compare `apps/desktop/electron/env.cts`).
    "APPDIR",
    "APPIMAGE",
    "ARGV0",
    "CHROME_DESKTOP",
    "CHROME_DEVEL_SANDBOX",
    "CHROME_WRAPPER",
    "ELECTRON_NO_ATTACH_CONSOLE",
    "ELECTRON_RUN_AS_NODE",
    "MallocNanoZone",
    "ORIGINAL_XDG_CURRENT_DESKTOP",
    "OWD",
    // Of the systemd service the daemon may be.
    "INVOCATION_ID",
    "JOURNAL_STREAM",
    "LISTEN_FDNAMES",
    "LISTEN_FDS",
    "LISTEN_PID",
    "MAINPID",
    "MANAGERPID",
    "MANAGERPIDFDID",
    "MEMORY_PRESSURE_WATCH",
    "MEMORY_PRESSURE_WRITE",
    "NOTIFY_SOCKET",
    "SYSTEMD_EXEC_PID",
    // Of the terminal or the shell the daemon was started from.
    "ALACRITTY_LOG",
    "ALACRITTY_SOCKET",
    "ALACRITTY_WINDOW_ID",
    "COLUMNS",
    "ITERM_PROFILE",
    "ITERM_SESSION_ID",
    "LINES",
    "OLDPWD",
    "PWD",
    "SHLVL",
    "STY",
    "TERMCAP",
    "TERMINAL_EMULATOR",
    "TERMINFO",
    "TERM_SESSION_ID",
    "TILIX_ID",
    "TMUX",
    "TMUX_PANE",
    "VTE_VERSION",
    "WINDOW",
    "WINDOWID",
    "_",
    // Of a `nix develop` around the daemon.
    "IN_NIX_SHELL",
    // With these set a login shell thinks its startup files have been read.
    "__ETC_BASHRC_SOURCED",
    "__ETC_PROFILE_DONE",
    "__ETC_PROFILE_SOURCED",
    "__ETC_ZPROFILE_SOURCED",
    "__ETC_ZSHENV_SOURCED",
    "__ETC_ZSHRC_SOURCED",
    "__HM_SESS_VARS_SOURCED",
    "__HM_ZSH_SESS_VARS_SOURCED",
    "__NIXOS_SET_ENVIRONMENT_DONE",
    "__fish_nixos_env_preinit_sourced",
];

const LEFT_OUT_PREFIXES: &[&str] =
    &["QCC_", "GHOSTTY_", "KITTY_", "KONSOLE_", "TERM_PROGRAM", "VSCODE_", "WEZTERM_", "ZELLIJ"];

/// The environment of a login shell in a terminal of ours, made of the one we run in.
pub fn environment(
    ours: impl IntoIterator<Item = (OsString, OsString)>,
) -> Vec<(OsString, OsString)> {
    let foreign = |name: &OsStr| {
        let name = name.to_string_lossy();
        LEFT_OUT.contains(&&*name)
            || LEFT_OUT_PREFIXES.iter().any(|prefix| name.starts_with(prefix))
            || matches!(&*name, "TERM" | "COLORTERM")
    };
    let mut env: Vec<_> = ours.into_iter().filter(|(name, _)| !foreign(name)).collect();
    for (name, value) in [
        ("TERM", "xterm-256color"),
        ("COLORTERM", "truecolor"),
        ("TERM_PROGRAM", "qcc"),
        ("TERM_PROGRAM_VERSION", env!("CARGO_PKG_VERSION")),
    ] {
        env.push((name.into(), value.into()));
    }
    env
}

/// `cwd`, or the nearest directory above it that is there.
pub(crate) fn existing_dir(cwd: &Path) -> &Path {
    cwd.ancestors().find(|dir| dir.is_dir()).unwrap_or(Path::new("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_login_shell() {
        let passwd = "root:x:0:0:System administrator:/root:/bin/bash\n\
                      # a comment\n\
                      me:x:1000:100:Me:/home/me:/usr/bin/fish\n\
                      bare:x:1001:100::/home/bare:\n";
        assert_eq!(login_shell(passwd, 1000), Some("/usr/bin/fish"));
        assert_eq!(login_shell(passwd, 1001), None);
        assert_eq!(login_shell(passwd, 7), None);
    }

    #[test]
    fn the_environment_is_of_a_terminal_not_of_the_daemon() {
        let ours = [
            ("HOME", "/home/me"),
            ("QCC_THREAD_ID", "thr_1"),
            ("ELECTRON_RUN_AS_NODE", "1"),
            ("TERM", "dumb"),
            ("TERM_PROGRAM", "ghostty"),
            ("SHLVL", "3"),
            ("__ETC_PROFILE_DONE", "1"),
            ("SSH_AUTH_SOCK", "/run/agent"),
        ];
        let env = environment(ours.map(|(name, value)| (name.into(), value.into())));
        let get = |name: &str| {
            let found: Vec<_> = env.iter().filter(|(n, _)| n == name).collect();
            assert!(found.len() < 2, "{name} is there twice");
            found.first().map(|(_, value)| value.to_string_lossy().into_owned())
        };
        assert_eq!(get("HOME").as_deref(), Some("/home/me"));
        assert_eq!(get("SSH_AUTH_SOCK").as_deref(), Some("/run/agent"));
        assert_eq!(get("TERM").as_deref(), Some("xterm-256color"));
        assert_eq!(get("COLORTERM").as_deref(), Some("truecolor"));
        assert_eq!(get("TERM_PROGRAM").as_deref(), Some("qcc"));
        for gone in ["QCC_THREAD_ID", "ELECTRON_RUN_AS_NODE", "SHLVL", "__ETC_PROFILE_DONE"] {
            assert_eq!(get(gone), None);
        }
    }

    #[test]
    fn a_command_is_quoted_whole() {
        let line = Kind::Posix.marked("echo 'it'\ntrue", "m").unwrap();
        assert!(line.contains(r"eval 'echo '\''it'\''"), "{line}");
        let line = Kind::Fish.marked(r"echo 'a\b'", "m").unwrap();
        assert!(line.contains(r"eval 'echo \'a\\b\''"), "{line}");
        assert_eq!(Kind::Unknown.marked("ls", "m"), None);
    }
}
