# Releases

How releases are versioned, tagged and built. Installing one is described in
[Installation](installation.md).

## Versioning

qcc has three versions, and each says something different.

| Version | Where | What it covers |
| --- | --- | --- |
| Product | `version` under `[workspace.package]` in `Cargo.toml` | the release: every crate and the desktop app (`electron/package.json` has no version of its own) take it from there |
| Protocol | `PROTOCOL_VERSION` in `crates/qcc-protocol/src/lib.rs`, an integer | the JSON-RPC between `qccd` and its clients (the CLI, the app); they refuse each other when it differs |
| Plugin API | `package qcc:plugin@X.Y.Z` in `wit/plugin.wit` and `API_VERSION` (`"X.Y"`) in `crates/qcc-plugin-host/src/manifest.rs` | the contract plugins are built against; the two change together, and so does `api` in the `plugin.toml` of the plugins in `plugins/` |

### The product version

The product follows [SemVer](https://semver.org/) and stays at `0.x` for now:

- `0.MINOR.0` for breaking or notable changes: a new protocol version, a breaking change of the
  plugin API, a change of the data format that existing data is not migrated to, incompatible
  changes of CLI commands or flags, large features.
- `0.x.PATCH` for fixes and small changes that leave the protocol alone.
- `1.0.0` once the plugin API and the CLI are stable and come with a promise of compatibility.

A release that raises the protocol or the plugin API is at least a minor release, and its changelog
says so.

The product version is changed only by the release commit on `main`. Task branches leave it alone,
so branches worked on side by side do not conflict over it.

### The protocol and the plugin API

`PROTOCOL_VERSION` goes up with every change of the RPC that a client or a daemon of another build
would trip over: a method added, removed or renamed, a parameter or a result changed incompatibly.
It is raised in the same branch that changes the protocol, not at release time.

The plugin API goes up when the interface of plugins changes: `wit/plugin.wit`, the imports the host
provides, the permissions. Before 1.0 a breaking change raises the minor version (`0.1.0` →
`0.2.0`); a host loads only plugins built for exactly its `X.Y`. Like the protocol, it is raised in
the branch that makes the change.

### Changelog

`CHANGELOG.md` follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/): a section per
version, headed `## [X.Y.Z] - YYYY-MM-DD`, with `Added`, `Changed`, `Fixed` and `Removed` groups.
It is written at release time from `git log <previous tag>..HEAD`, grouped by what users notice
rather than commit by commit. Task branches do not keep an `Unreleased` section.

dist takes the section whose heading matches the version of the tag and uses it as the body of the
GitHub Release (its title becomes the release's name), so the heading has to carry the exact
version: `## [X.Y.Z] - YYYY-MM-DD`.

### Tags

Release the final `X.Y.Z` directly, without a release candidate. Tags are made on `main` only and
look like `vX.Y.Z`; dist requires the version in `Cargo.toml` to match the tag. Create tags and
push only at the user's request.

For an already installed RC `.deb`, dpkg reads `0.1.0-rc.1` as the upstream version `0.1.0` with
the Debian revision `rc.1`, which sorts after `0.1.0`. Installing the corresponding final `.deb` is
therefore a downgrade to apt: remove the candidate first (`sudo apt remove qcc`) or install with
`sudo apt install --allow-downgrades ./qcc_<version>_amd64.deb`.

Releases are made when there is something to release, not after every merge.

## Making a release

On a clean `main`, with `vPREV` the previous tag:

1. Write the section of the new version in `CHANGELOG.md` from `git log vPREV..HEAD`. Commit it.
2. Set `[workspace.package] version` in `Cargo.toml` and run `cargo check` so that `Cargo.lock`
   follows. Check the release notes with `dist plan` (see below). Commit both as
   `Release X.Y.Z`.
3. At the user's request, tag that commit and push `main` and the tag:

   ```sh
   git tag vX.Y.Z
   git push origin main vX.Y.Z
   ```

The tag starts `.github/workflows/release.yml`:

- **dist** ([axodotdev/cargo-dist](https://github.com/axodotdev/cargo-dist), configured in
  `dist-workspace.toml`) builds `qcc`, `qccd` and `qcc-speech` for Linux (x86_64, aarch64) on Ubuntu 22.04
  (for an older glibc) and for Apple silicon on `macos-26` runners, and writes the archives,
  checksums and shell installers;
- `.github/workflows/desktop.yml`, which the release workflow calls, builds the desktop bundles
  with `apps/desktop/electron/build/package.mjs`, putting the programs built by dist inside them,
  with a `.sha256` next to each bundle for `install.sh`. It then starts every bundle on a clean
  machine (`electron/build/smoke.mjs`): the window must open and connect to the daemon it carries,
  or there is no release;
- then one GitHub Release with all of it is created.

On pull requests the workflow only runs `dist plan`. `desktop.yml` runs by itself on pull requests
that touch the app, and by hand (`gh workflow run desktop.yml --ref <branch>`), with the programs
built from the same commit. Run it before tagging a release that changes the packaging or Electron's
version: nothing else here starts the app on macOS. Its artifacts have the bundles and a picture of
the window.

The macOS app is signed ad hoc, which Apple silicon requires, with the entitlements in
`electron/build/entitlements.plist` (JIT, the microphone); there is no Apple developer's signature
and no notarization, see [Installation](installation.md#installing-a-release).

`release.yml` is generated: do not edit it by hand. Change `dist-workspace.toml` (or
`.github/build-setup.yml`, the extra steps of every build job) and run `dist generate`; `dist plan`
fails while the file is out of date. The plan of a tag, with the release notes it will publish:

```sh
nix shell nixpkgs#cargo-dist -c dist plan --tag vX.Y.Z --output-format=json | jq -r '.announcement_title, .announcement_github_body'
```

GitHub retires old runner images (macOS 14 went in November 2026). The macOS label is pinned in two
places that must stay the same: `[dist.github-custom-runners]` in `dist-workspace.toml` and the
matrix of `.github/workflows/desktop.yml`. To move to a newer image, change both after checking the
labels against [actions/runner-images](https://github.com/actions/runner-images). `release.yml`
holds no labels: its build matrix comes from `dist plan` at run time, which `dist plan` shows
locally.

After `dist generate`, put the "manifest generated in this job" lines of the release step back: they
are the one edit of `release.yml` kept by hand, which `allow-dirty` in `dist-workspace.toml` is for.

`qcc-speech` is C++ inside, built by cmake with the flags in `.cargo/config.toml`: on x86-64 for any
processor with AVX2, never for the one of the machine that builds it. On an older processor the
program says so and exits, and the settings show voice models as unavailable.

A local dry run of one target:

```sh
nix shell nixpkgs#cargo-dist -c nix develop -c dist build --artifacts=local --target=x86_64-unknown-linux-gnu
```

The desktop bundles can be built locally the same way the release does it (`dpkg-deb` and
`mksquashfs` are needed; a `.dmg` only on macOS), and started:

```sh
cargo build --release -p qcc-daemon -p qcc-cli -p qcc-speech
cd apps/desktop
nix develop ../..#desktop -c bash -c 'pnpm install --frozen-lockfile && pnpm run build && pnpm run build:electron'
nix shell nixpkgs#dpkg nixpkgs#squashfsTools nixpkgs#nodejs -c \
  node electron/build/package.mjs bundles /tmp/bundles --bin ../../target/release
node electron/build/smoke.mjs PATH/TO/qcc-desktop --shot window.png
```

Binaries built inside `nix develop` run only where that Nix store is; for bundles to give away take
the programs of a release.
