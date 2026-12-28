#!/usr/bin/env bash
# Retakes the pictures of docs/images/: see README.md next to this file.
set -euo pipefail
cd "$(dirname "$0")/../.."

# The tools of the flake's desktop shell, plus those of the same nixpkgs that only this needs.
if [[ -z "${QCC_SHOTS_SHELL:-}" ]]; then
  fonts=$(nix build --no-link --print-out-paths --inputs-from . \
    nixpkgs#inter nixpkgs#jetbrains-mono nixpkgs#dejavu_fonts | grep -v -- '-man$' | paste -sd:)
  exec nix develop .#desktop --command \
    nix shell --inputs-from . \
    nixpkgs#xvfb nixpkgs#xdotool nixpkgs#xsetroot nixpkgs#imagemagick nixpkgs#ffmpeg-full \
    nixpkgs#gifsicle nixpkgs#python3 nixpkgs#chromium --command \
    env QCC_SHOTS_SHELL=1 QCC_SHOTS_FONTS="$fonts" scripts/screenshots/shoot.sh "$@"
fi

if [[ -z "${QCC_SHOTS_NO_BUILD:-}" ]]; then
  (
    cd apps/desktop
    pnpm install --frozen-lockfile
    pnpm run build
    pnpm run build:electron
  )
  cargo build -p qcc-daemon -p qcc-cli
fi

exec node scripts/screenshots/shoot.mjs "$@"
