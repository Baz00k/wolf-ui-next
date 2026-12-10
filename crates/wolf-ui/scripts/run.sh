#!/usr/bin/env bash
# Build this worktree's wolf-ui-rune with the dev scenes and run it with the given args
# (e.g. --snap out.png --scene x).
# A lock serialises build+copy, so worktrees sharing one CARGO_TARGET_DIR never run each other's build.
# Software Vulkan (lavapipe) is used when no GPU is present.
set -euo pipefail
cd "$(dirname "$0")/.."
[ -f "$HOME/.local/lavapipe/env.sh" ] && . "$HOME/.local/lavapipe/env.sh"
# Resolve the cargo target dir instead of assuming one machine's path: honour
# CARGO_TARGET_DIR when set, otherwise ask cargo.
if [ -z "${CARGO_TARGET_DIR:-}" ]; then
  metadata="$(cargo metadata --format-version 1 --no-deps)"
  if command -v jq >/dev/null 2>&1; then
    CARGO_TARGET_DIR="$(jq -r .target_directory <<<"$metadata")"
  else
    CARGO_TARGET_DIR="$(python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])' <<<"$metadata")"
  fi
fi
# One private copy per worktree (on disk, not /tmp — /tmp is RAM-backed tmpfs here).
BIN_DIR="$HOME/.cache/wolf-ui-rune-bin/$(pwd | md5sum | cut -c1-12)"
mkdir -p "$BIN_DIR"
BIN="$BIN_DIR/wolf-ui-rune"
(
  flock 9
  cargo build --quiet --features dev-scenes
  cp "$CARGO_TARGET_DIR/debug/wolf-ui-rune" "$BIN.new" && mv -f "$BIN.new" "$BIN"
) 9>/tmp/wolf-ui-rune-build.lock
exec "$BIN" "$@"
