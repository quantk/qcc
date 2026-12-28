#!/bin/sh
# Installs qcc from a GitHub release: the CLI (`qcc`), the daemon (`qccd`) with the speech engine it
# runs (`qcc-speech`), and the desktop app.
#
#   curl -LsSf https://raw.githubusercontent.com/quantk/qcc/main/install.sh | sh
#
# The three programs come from the shell installers dist publishes with every release, run one after
# the other so that all of them land in the same directory ($XDG_BIN_HOME, or ~/.local/bin): qccd
# hands agents the qcc next to it and runs the qcc-speech there. Their options pass through the environment,
# e.g. QCC_CLI_INSTALL_DIR and QCC_DAEMON_INSTALL_DIR, or QCC_CLI_NO_MODIFY_PATH=1 and
# QCC_DAEMON_NO_MODIFY_PATH=1.
#
# The desktop app needs no root:
# - Linux x86_64: the AppImage is unpacked to ~/.local/lib/qcc-desktop (QCC_DESKTOP_INSTALL_DIR),
#   so it runs without FUSE, and gets a menu entry in ~/.local/share/applications.
# - macOS: qcc.app is copied from the .dmg to /Applications, or ~/Applications if that is not
#   writable (QCC_DESKTOP_INSTALL_DIR). Apple silicon only: 0.12.1 was the last release for Intel.
# Other platforms get only the CLI and the daemon.
#
# NixOS is better served by the flake (`nix profile install github:quantk/qcc`): the AppImage does
# not run there, so the app is skipped unless QCC_NO_DESKTOP=0 asks for it, and the CLI and the
# daemon, linked against glibc, are installed only if nix-ld provides the dynamic loader.
#
# QCC_VERSION=vX.Y.Z installs that tag instead of the latest release (pre-releases included).
# QCC_NO_DESKTOP=1, or `sh -s -- --no-desktop`, skips the desktop app.

set -eu

repo="https://github.com/quantk/qcc"

say() {
    printf 'qcc: %s\n' "$1"
}

warn() {
    printf 'qcc: warning: %s\n' "$1" >&2
}

fail() {
    printf 'qcc: error: %s\n' "$1" >&2
    exit 1
}

usage() {
    cat <<'EOF'
Installs the qcc CLI, the daemon and the desktop app.

Usage: install.sh [--no-desktop]

  --no-desktop   install only the CLI and the daemon (same as QCC_NO_DESKTOP=1)

Environment:
  QCC_VERSION=vX.Y.Z           install that release instead of the latest one
  QCC_NO_DESKTOP=1             skip the desktop app (=0 installs it on NixOS too, where it is
                               skipped by default)
  QCC_DESKTOP_INSTALL_DIR=DIR  where the app goes (Linux: the unpacked AppImage; macOS: the
                               directory that gets qcc.app)
  QCC_CLI_INSTALL_DIR, QCC_DAEMON_INSTALL_DIR, QCC_CLI_NO_MODIFY_PATH, QCC_DAEMON_NO_MODIFY_PATH
                               passed to the installers of the CLI and the daemon
EOF
}

desktop=yes
# Set only when QCC_NO_DESKTOP is explicitly false, which overrides the NixOS default.
desktop_forced=no
case "${QCC_NO_DESKTOP:-}" in
    "") ;;
    0 | false | no) desktop_forced=yes ;;
    *) desktop=no ;;
esac
for arg in "$@"; do
    case "$arg" in
        --no-desktop) desktop=no ;;
        -h | --help)
            usage
            exit 0
            ;;
        *) fail "unknown argument '$arg' (try --help)" ;;
    esac
done

os="$(uname -s)"
case "$os" in
    Linux | Darwin) ;;
    MINGW* | MSYS* | CYGWIN* | Windows_NT)
        fail "Windows is not supported: qccd listens on a unix socket. Use Linux, macOS or WSL."
        ;;
    *)
        fail "unsupported OS '$os': releases are built for Linux and macOS only."
        ;;
esac

arch="$(uname -m)"
# A shell running under Rosetta reports x86_64 on Apple silicon; the native app is the better one.
if [ "$os" = Darwin ] && [ "$arch" = x86_64 ] &&
    [ "$(sysctl -n sysctl.proc_translated 2>/dev/null || true)" = 1 ]; then
    arch=arm64
fi
if [ "$os" = Darwin ] && [ "$arch" = x86_64 ]; then
    wanted="${QCC_VERSION:-}"
    case "${wanted#v}" in
        0.[0-9].* | 0.1[01].* | 0.12.[01] | 0.12.[01]-*) ;;
        *)
            fail "there are no builds of qcc for Intel Macs any more. The last release with them is 0.12.1; to install it:
    curl -LsSf https://raw.githubusercontent.com/quantk/qcc/main/install.sh | QCC_VERSION=v0.12.1 sh"
            ;;
    esac
fi

nixos=no
if [ "$os" = Linux ]; then
    if [ -e /etc/NIXOS ] || grep -qx 'ID="\{0,1\}nixos"\{0,1\}' /etc/os-release 2>/dev/null; then
        nixos=yes
    fi
fi
if [ "$nixos" = yes ]; then
    flake_hint="Install qcc with Nix instead: 'nix profile install github:quantk/qcc', or add github:quantk/qcc as a flake input (see $repo/blob/main/docs/installation.md#nix-and-nixos)."
    case "$arch" in
        aarch64 | arm64) loader=/lib/ld-linux-aarch64.so.1 ;;
        *) loader=/lib64/ld-linux-x86-64.so.2 ;;
    esac
    # The release binaries are linked against glibc and expect its loader at the usual path, which
    # on NixOS exists only with nix-ld (programs.nix-ld.enable).
    if [ ! -e "$loader" ]; then
        fail "this is NixOS, where the release binaries do not run without nix-ld ($loader is missing). $flake_hint"
    fi
    warn "this is NixOS. $flake_hint"
    if [ "$desktop" = yes ] && [ "$desktop_forced" = no ]; then
        warn "the desktop app (an AppImage) does not start on NixOS, so it is skipped; QCC_NO_DESKTOP=0 installs it anyway. The CLI and the daemon are installed and run through nix-ld."
        desktop=no
    fi
fi

# fetch URL FILE saves the body of URL to FILE, failing on HTTP errors.
if command -v curl >/dev/null 2>&1; then
    fetch() {
        curl --proto '=https' --tlsv1.2 -LsSf -o "$2" "$1"
    }
elif command -v wget >/dev/null 2>&1; then
    fetch() {
        wget --https-only -q -O "$2" "$1"
    }
else
    fail "neither curl nor wget is installed; install one of them and run this again."
fi

tmp="$(mktemp -d)"
mounted=""
staging=""
cleanup() {
    [ -z "$staging" ] || rm -rf "$staging"
    if [ -n "$mounted" ]; then
        hdiutil detach "$mounted" -quiet || hdiutil detach "$mounted" -force -quiet || true
    fi
    rm -rf "$tmp"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

# Everything comes from one tag, so the app and the CLI are of the same release even if a new one
# is published halfway through. The desktop bundles carry the version in their names, and the
# manifest dist publishes with every release names its tag.
if [ -n "${QCC_VERSION:-}" ]; then
    case "$QCC_VERSION" in
        v*) tag="$QCC_VERSION" ;;
        *) tag="v$QCC_VERSION" ;;
    esac
else
    fetch "$repo/releases/latest/download/dist-manifest.json" "$tmp/dist-manifest.json" ||
        fail "could not download the manifest of the latest release (see $repo/releases)"
    tag="$(sed -n 's/.*"announcement_tag": *"\([^"]*\)".*/\1/p' "$tmp/dist-manifest.json" | head -n 1)"
    [ -n "$tag" ] || fail "the manifest of the latest release does not name its tag"
fi
version="${tag#v}"
base="$repo/releases/download/$tag"

say "installing qcc $tag"

# qccd looks for the speech engine beside itself.
QCC_SPEECH_INSTALL_DIR="${QCC_SPEECH_INSTALL_DIR:-${QCC_DAEMON_INSTALL_DIR:-}}"
QCC_SPEECH_NO_MODIFY_PATH="${QCC_SPEECH_NO_MODIFY_PATH:-${QCC_DAEMON_NO_MODIFY_PATH:-}}"
export QCC_SPEECH_INSTALL_DIR QCC_SPEECH_NO_MODIFY_PATH

for part in cli daemon speech; do
    installer="$tmp/qcc-$part-installer.sh"
    url="$base/qcc-$part-installer.sh"
    if ! fetch "$url" "$installer"; then
        if [ "$part" = speech ]; then
            warn "no speech engine for voice input: $url is not there (releases up to 0.15 have none)"
            continue
        fi
        fail "could not download $url (is there such a release? see $repo/releases)"
    fi
    sh "$installer" || fail "the installer of qcc-$part failed"
done

# sha256_of FILE prints the SHA-256 of FILE, or nothing if there is no tool to compute it.
sha256_of() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d ' ' -f 1
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" | cut -d ' ' -f 1
    elif command -v openssl >/dev/null 2>&1; then
        openssl dgst -sha256 "$1" | sed 's/.*= *//'
    fi
}

# download_bundle NAME FILE downloads the release asset NAME to FILE and checks it against the
# checksum the release publishes: NAME.sha256, or its line in sha256.sum.
download_bundle() {
    say "downloading $1"
    fetch "$base/$1" "$2" ||
        fail "could not download $base/$1; install without the app with QCC_NO_DESKTOP=1"
    expected=""
    if fetch "$base/$1.sha256" "$tmp/bundle.sha256" 2>/dev/null; then
        expected="$(cut -d ' ' -f 1 "$tmp/bundle.sha256")"
    elif fetch "$base/sha256.sum" "$tmp/sha256.sum" 2>/dev/null; then
        expected="$(awk -v name="$1" '$2 == name || $2 == "*" name { print $1; exit }' "$tmp/sha256.sum")"
    fi
    if [ -z "$expected" ]; then
        warn "the release publishes no checksum of $1; it is not verified"
        return
    fi
    actual="$(sha256_of "$2")"
    if [ -z "$actual" ]; then
        warn "no sha256sum, shasum or openssl to verify $1 with; it is not verified"
    elif [ "$actual" != "$expected" ]; then
        fail "$1 does not match its checksum (expected $expected, got $actual)"
    fi
}

# desktop_entry_escape STRING quotes STRING for the Exec key of a .desktop file.
desktop_entry_escape() {
    printf '"%s"' "$(printf '%s' "$1" | sed -e 's/[\\"`$]/\\\\&/g' -e 's/%/%%/g')"
}

install_desktop_linux() {
    dest="${QCC_DESKTOP_INSTALL_DIR:-$HOME/.local/lib/qcc-desktop}"
    parent="$(dirname "$dest")"
    mkdir -p "$parent"
    dest="$(cd "$parent" && pwd)/$(basename "$dest")"
    # Replacing the previous install must not wipe a directory that is not one.
    if [ -e "$dest" ] && [ ! -e "$dest/AppRun" ] && [ -n "$(ls -A "$dest" 2>/dev/null)" ]; then
        fail "$dest exists and is not an unpacked qcc AppImage; remove it or set QCC_DESKTOP_INSTALL_DIR"
    fi
    # Unpacked next to its destination: /tmp may be mounted noexec, and the AppImage has to run to
    # unpack itself.
    staging="$(mktemp -d "$parent/.qcc-desktop.XXXXXX")"
    appimage="$staging/qcc.AppImage"
    download_bundle "qcc_${version}_amd64.AppImage" "$appimage"
    chmod +x "$appimage"
    # Unpacking needs no FUSE, unlike running the AppImage, and libfuse2 is often missing.
    (cd "$staging" && ./qcc.AppImage --appimage-extract >/dev/null) ||
        fail "could not unpack the AppImage"
    rm -rf "$dest"
    mv "$staging/squashfs-root" "$dest"
    rm -rf "$staging"
    staging=""

    applications="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
    mkdir -p "$applications"
    cat >"$applications/qcc.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=qcc
Comment=A control center for coding agents
Exec=$(desktop_entry_escape "$dest/AppRun")
Icon=$dest/qcc.png
Categories=Development;
StartupWMClass=qcc-desktop
Terminal=false
EOF
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database "$applications" >/dev/null 2>&1 || true
    fi
    say "installed the desktop app to $dest; it is 'qcc' in the applications menu"

    # Chromium's sandbox needs user namespaces, which AppArmor keeps from programs without a
    # profile on Ubuntu 23.10 and later. Allowing them takes root, so it is left to the user.
    restricted=/proc/sys/kernel/apparmor_restrict_unprivileged_userns
    if [ "$(cat "$restricted" 2>/dev/null)" = 1 ] && [ -e "$dest/apparmor-profile" ]; then
        sed "s|@PROGRAM@|$dest/qcc-desktop|" "$dest/apparmor-profile" >"$dest/apparmor-profile.new"
        mv "$dest/apparmor-profile.new" "$dest/apparmor-profile"
        if ! grep -qsF "$dest/qcc-desktop" /etc/apparmor.d/qcc-desktop; then
            warn "this system keeps user namespaces from the app, and it does not start without its sandbox. Allow them once:
    sudo install -m 644 $dest/apparmor-profile /etc/apparmor.d/qcc-desktop && sudo apparmor_parser -r /etc/apparmor.d/qcc-desktop
or install the .deb of the release instead, which needs no such step."
        fi
    fi
}

install_desktop_macos() {
    case "$arch" in
        arm64 | aarch64) dmg="qcc_${version}_aarch64.dmg" ;;
        # Up to 0.12.1.
        x86_64) dmg="qcc_${version}_x64.dmg" ;;
        *)
            warn "there is no desktop app for macOS on $arch; installed only the CLI and the daemon"
            return
            ;;
    esac
    if [ -n "${QCC_DESKTOP_INSTALL_DIR:-}" ]; then
        dest="$QCC_DESKTOP_INSTALL_DIR"
        mkdir -p "$dest"
    elif [ -w /Applications ]; then
        dest=/Applications
    else
        dest="$HOME/Applications"
        mkdir -p "$dest"
    fi
    download_bundle "$dmg" "$tmp/$dmg"
    mkdir "$tmp/mount"
    hdiutil attach -nobrowse -readonly -noautoopen -mountpoint "$tmp/mount" "$tmp/$dmg" >/dev/null ||
        fail "could not open $dmg"
    mounted="$tmp/mount"
    [ -d "$mounted/qcc.app" ] || fail "$dmg has no qcc.app"
    rm -rf "$dest/qcc.app" || fail "could not remove the old $dest/qcc.app"
    ditto "$mounted/qcc.app" "$dest/qcc.app" || fail "could not copy qcc.app to $dest"
    hdiutil detach "$mounted" -quiet || warn "could not detach $mounted"
    mounted=""
    # The app is not signed or notarized: with the quarantine flag Gatekeeper calls it damaged.
    xattr -dr com.apple.quarantine "$dest/qcc.app" 2>/dev/null || true
    say "installed the desktop app to $dest/qcc.app"
}

if [ "$desktop" = no ]; then
    say "skipping the desktop app"
elif [ "$os" = Linux ] && [ "$arch" = x86_64 ]; then
    install_desktop_linux
elif [ "$os" = Darwin ]; then
    install_desktop_macos
else
    say "there is no desktop app for $os on $arch; installed only the CLI and the daemon"
fi

# The installed qcc, where dist's installer puts it.
installed_qcc() {
    for dir in "${QCC_CLI_INSTALL_DIR:-}" "${QCC_CLI_INSTALL_DIR:+$QCC_CLI_INSTALL_DIR/bin}" \
        "${XDG_BIN_HOME:-}" "${XDG_DATA_HOME:+$XDG_DATA_HOME/../bin}" "$HOME/.local/bin"; do
        if [ -n "$dir" ] && [ -x "$dir/qcc" ]; then
            printf '%s\n' "$dir/qcc"
            return
        fi
    done
}

# A daemon of another release keeps running the old code, and one of another protocol version
# refuses the new CLI and app. It runs the user's threads, so it is only pointed out, not stopped.
qcc_bin="$(installed_qcc)"
if [ "$nixos" = yes ] && [ -n "$qcc_bin" ] && ! "$qcc_bin" --version >/dev/null 2>&1; then
    fail "the installed $qcc_bin does not run: nix-ld probably lacks libgcc_s (programs.nix-ld.libraries). $flake_hint"
fi
if [ -n "$qcc_bin" ] && status="$("$qcc_bin" --json daemon status 2>/dev/null)"; then
    running="$(printf '%s' "$status" | sed -n 's/.*"version": *"\([^"]*\)".*/\1/p')"
    pid="$(printf '%s' "$status" | sed -n 's/.*"pid": *\([0-9]*\).*/\1/p')"
    if [ -n "$running" ] && [ "$running" != "$version" ]; then
        warn "qccd $running is running (pid $pid). Restart it to get $version: stop it with 'kill $pid' once its agents are idle, then start qccd (or open the app, which starts it)."
    fi
fi

say "done: qcc $tag is installed. Start with 'qcc thread list'; see $repo#getting-started"
