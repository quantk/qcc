#!/usr/bin/env bash
# The checks of the desktop app. Run inside `nix develop .#desktop`.
set -euo pipefail
cd "$(dirname "$0")/../apps/desktop"

pnpm install --frozen-lockfile
pnpm typecheck
pnpm check:design
pnpm test
pnpm exec vite build
pnpm run build:electron
