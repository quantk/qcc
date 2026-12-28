# Installation

qcc runs on Linux (x86_64, aarch64) and macOS (Apple silicon). Windows is not supported:
`qccd` listens on a unix socket. Releases are built by GitHub Actions and published on the
[releases page](https://github.com/quantk/qcc/releases).

Pick one way to install it:

- **Linux (other than NixOS) and macOS:** [`install.sh`](#installing-a-release) installs the
  release binaries and the desktop app with one command.
- **Nix and NixOS:** [the flake](#nix-and-nixos), `nix profile install github:quantk/qcc` or a
  flake input. On NixOS this is the way: the desktop app from `install.sh` does not start there.
- **Working on qcc itself:** [build it from source](#building-from-source).

## Installing a release

`install.sh` in the root of the repository installs the CLI, the daemon and the desktop app of the
latest release, without root:

```sh
curl -LsSf https://raw.githubusercontent.com/quantk/qcc/main/install.sh | sh
```

It first finds the tag of the release: `QCC_VERSION=vX.Y.Z` names it (pre-releases included,
`curl ... | QCC_VERSION=v0.1.0 sh`), otherwise it is the `announcement_tag` of the latest release's
`dist-manifest.json`. Everything else is downloaded from that tag, so the parts always come from one
release, and the tag gives the version in the names of the desktop bundles.

**CLI and daemon.** The script runs the shell installers that dist publishes with the release, one
each for `qcc-cli`, `qcc-daemon` and `qcc-speech` (the engine of voice input), so all go to the same
directory (`$XDG_BIN_HOME`, or `~/.local/bin`): `qccd` hands agents the `qcc` next to it and runs
the `qcc-speech` there. The installers' own settings pass through the environment:
`QCC_CLI_INSTALL_DIR` and `QCC_DAEMON_INSTALL_DIR` for another directory (the engine follows the
daemon), `QCC_CLI_NO_MODIFY_PATH=1` and `QCC_DAEMON_NO_MODIFY_PATH=1` to leave the shell profiles
alone.

**Desktop app.** `QCC_NO_DESKTOP=1` or `sh -s -- --no-desktop` skips it;
`QCC_DESKTOP_INSTALL_DIR` puts it elsewhere.

- **Linux x86_64:** the script downloads `qcc_<version>_amd64.AppImage` and unpacks it with
  `--appimage-extract` to `~/.local/lib/qcc-desktop`, so it runs without FUSE (libfuse2 is often
  missing), and writes `qcc.desktop` to `${XDG_DATA_HOME:-~/.local/share}/applications`, which
  starts `AppRun` of the unpacked image with its icon. Running the script again replaces both. The
  app needs GTK 3 and NSS, which desktops have, and glibc 2.35 (Ubuntu 22.04 or newer, or an
  equivalent). On Ubuntu 23.10 and later it also needs [one step with root](#the-sandbox-on-ubuntu),
  which the script prints. `~/.local/lib/qcc` is a different thing: the build `./dev app` installs.
- **macOS:** the script downloads `qcc_<version>_aarch64.dmg`, attaches it with `hdiutil`, copies `qcc.app` to
  `/Applications` (to `~/Applications` if `/Applications` is not writable), clears the quarantine
  flag and detaches the image. The app has no signature of an Apple developer and is not
  notarized; with the flag Gatekeeper would call it damaged. macOS 12 or newer.
- **Intel Macs** have no builds after 0.12.1, neither of the app nor of the CLI and the daemon: the
  script says so and installs nothing. `QCC_VERSION=v0.12.1` installs that last release. In a
  terminal that runs under Rosetta on Apple silicon the script installs the native builds.
- **Linux aarch64** has no desktop build: the script says so and installs only the CLI and the
  daemon.

A bundle is checked against `<bundle>.sha256` of the release (published by the desktop workflow),
or its line in `sha256.sum`; without either the script warns that it is not verified.

At the end the script asks the running daemon for its version (`qcc daemon status`). If a `qccd` of
another release is running, it says so with its pid: that daemon runs the old code and may speak
another protocol than the new CLI and app. The script does not stop it, since it runs your
threads; stop it yourself when the agents are idle and start the new one (or open the app, which
starts it).

**NixOS.** The AppImage does not start on NixOS (it looks for libGL, libX11, fontconfig and the
like in `/usr/lib`), so there the script skips the app and points to the
[flake](#nix-and-nixos); `QCC_NO_DESKTOP=0` makes it install the app anyway. The `qcc` and `qccd`
of a release are linked against glibc and run on NixOS only through
[nix-ld](https://github.com/nix-community/nix-ld) (`programs.nix-ld.enable = true`): with it the
script installs them as usual, without it it stops and installs nothing.

### By hand

The dist installers can also be run by hand; install all three, or leave out `qcc-speech` if you do
without speech recognition on your computer:

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/quantk/qcc/releases/latest/download/qcc-cli-installer.sh | sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/quantk/qcc/releases/latest/download/qcc-daemon-installer.sh | sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/quantk/qcc/releases/latest/download/qcc-speech-installer.sh | sh
```

`releases/latest` is the latest final release; a pre-release is reached through its tag,
`releases/download/vX.Y.Z-rc.N/...`.

The same binaries are in the `qcc-cli-<target>.tar.xz`, `qcc-daemon-<target>.tar.xz` and
`qcc-speech-<target>.tar.xz` archives of the release, with a `.sha256` next to each.

The desktop bundles can be installed by hand as well. They carry their own `qccd`, `qcc` and
`qcc-speech`:

- **Linux:** `qcc_<version>_amd64.deb` (`sudo apt install ./qcc_<version>_amd64.deb`; it also puts
  them in `/usr/bin`) or `qcc_<version>_amd64.AppImage` (`chmod +x` and run it; this
  needs FUSE's `fusermount`). On Debian and Ubuntu take the `.deb`: it needs nothing else for
  [the sandbox](#the-sandbox-on-ubuntu).
- **macOS (Apple silicon):** `qcc_<version>_aarch64.dmg`. After copying the app to Applications,
  clear the quarantine flag:

  ```sh
  xattr -d com.apple.quarantine /Applications/qcc.app
  ```

The app starts the `qccd` bundled with it when no daemon is running; the daemon keeps running after
the window is closed. If you have installed the CLI too, keep both from the same release: a daemon
and an app of different protocol versions refuse to talk to each other.

### The sandbox on Ubuntu

The app draws its pages in Chromium's sandbox and does not start without it; it never turns the
sandbox off by itself. The sandbox is made of user namespaces, and Ubuntu 23.10 and later (and other
systems with `kernel.apparmor_restrict_unprivileged_userns=1`) give those only to programs AppArmor
knows. So:

- **the `.deb`** works as it is: it installs Chromium's helper for this case, `chrome-sandbox`, which
  belongs to root;
- **the app from `install.sh`** needs an AppArmor profile, once. The script writes it beside the app
  and prints the commands:

  ```sh
  sudo install -m 644 ~/.local/lib/qcc-desktop/apparmor-profile /etc/apparmor.d/qcc-desktop
  sudo apparmor_parser -r /etc/apparmor.d/qcc-desktop
  ```

- **the AppImage run as a file** is mounted in another place every time, so no profile fits it.
  Install the `.deb`, or let `install.sh` unpack it.

There is no way around root here that keeps the sandbox. Do not run the app with `--no-sandbox`.

## Nix and NixOS

The AppImage does not run on NixOS: it expects libGL, libX11, fontconfig and the like in
`/usr/lib`. The flake of the repository builds qcc instead, on Linux (x86_64, aarch64). There is no
binary cache: the packages are built from source on your machine, which takes a while the first
time (the desktop app the longest).

| Package | What is in it |
| --- | --- |
| `qcc` | the CLI `qcc`, the daemon `qccd` and its speech engine `qcc-speech` |
| `desktop` | the desktop app `qcc-desktop` with its menu entry and icons, plus all of `qcc` |
| `default` | the same as `desktop`: everything |

Try it or install it into your profile:

```sh
nix run github:quantk/qcc            # open the app (also: #desktop)
nix run github:quantk/qcc#qcc -- thread list
nix profile install github:quantk/qcc        # or github:quantk/qcc#qcc for the CLI and daemon only
```

In a flake of your own (NixOS or Home Manager):

```nix
{
  inputs.qcc = {
    url = "github:quantk/qcc";
    inputs.nixpkgs.follows = "nixpkgs"; # optional: build against your nixpkgs
  };

  # in a NixOS module:
  environment.systemPackages = [ inputs.qcc.packages.${pkgs.system}.default ];
  # or in Home Manager:
  home.packages = [ inputs.qcc.packages.${pkgs.system}.default ];
}
```

`overlays.default` adds `qcc` and `qcc-desktop` to `pkgs` for those who prefer overlays.

`nix flake update qcc` moves to the latest `main`. To stay on a release, pin its tag:
`url = "github:quantk/qcc/vX.Y.Z"` (or `nix profile install github:quantk/qcc/vX.Y.Z`), and change
the tag to update. Where user namespaces are turned off, NixOS needs
`security.chromiumSuidSandbox.enable = true` for the app's sandbox. The packages first appear in the
release after 0.4.0; older tags have none.

The app starts the `qccd` from its own package when no daemon is running, and that daemon hands
agents the `qcc` next to it, so `PATH` does not matter. qcc has no updater of its own: a Nix
install is updated only through Nix.

## Building from source

qcc is developed on Linux. Everything builds inside a Nix flake, and `./dev` enters it by itself:

```sh
git clone https://github.com/quantk/qcc.git && cd qcc
./dev app        # build a release, install it to ~/.local/lib/qcc and open the app
```

The CLI of that build is `~/.local/lib/qcc/qcc`; put the directory on your `PATH` to call it as
`qcc`. Running `./dev app` again rebuilds and updates it; see
[Running the desktop app](development.md#running-the-desktop-app).
The other commands for working on qcc itself are in [Development](development.md).

## Installing the agents

qcc does not bring an agent of its own. Install the agents you want and log in to them as usual:

| Agent | Program |
| --- | --- |
| Claude Code | `claude` |
| Codex | `codex` |
| opencode | `opencode` |
| Antigravity | `agy` |
| Cursor | `agent` |
| DeepSeek Harness | `dsh` |

qcc finds them in `PATH`, or you can point it at a binary in the settings (`qcc settings program`,
or **Settings** in the app). The versions qcc was tested with and what is special about each agent are
in [Agents](agents.md#supported-agents); DeepSeek Harness has its own notes on
[signing in](agents.md#signing-in).

## Starting the daemon

Everything goes through `qccd`, the daemon. The desktop app starts the `qccd` it carries when no
daemon is running; without the app, start it yourself:

```sh
qccd                 # in the foreground; logs go to stderr
qcc daemon status    # is it running, which version, where its data and socket are
```

The daemon keeps running after the app's window is closed, and agents go on working in it. Its data
(the journal, installed plugins, settings) lives in `~/.local/share/qcc` (`--data-dir` or
`QCC_DATA_DIR`), and it listens on `$XDG_RUNTIME_DIR/qcc/qccd.sock` (`--socket` or `QCC_SOCKET`).

### The daemon's cgroup

On Linux with a user systemd the daemon and the app each move to a scope of their own as they start
(`qccd-<pid>.scope`, `app-qcc\x2ddesktop-<pid>.scope`), however they were started. Otherwise they
would share the cgroup of the terminal, and running out of memory there would take them along.
[Agents' sessions](agents.md#when-memory-runs-out) get theirs too. A daemon that already has a
cgroup to itself, such as your own systemd service, stays in it.

The user's systemd stops at the last logout, and so does the daemon in it. To keep it running, allow
that once with `loginctl enable-linger`. A daemon started in a login without a desktop (SSH, a
console) and without lingering is not moved, nor are its agents, so that logging out does not stop
them.

Next: [Quick start](quick-start.md).
