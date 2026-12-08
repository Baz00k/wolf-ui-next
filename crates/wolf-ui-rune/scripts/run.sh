#!/usr/bin/env bash
# Build this worktree's wolf-ui-rune and run it with the given args (e.g. --snap out.png --scene x).
# A lock serialises build+copy because parallel worktrees share one target dir (.cargo/config.toml).
# Software Vulkan (lavapipe) is used when no GPU is present.
set -euo pipefail
cd "$(dirname "$0")/.."
[ -f "$HOME/.local/lavapipe/env.sh" ] && . "$HOME/.local/lavapipe/env.sh"
# One private copy per worktree (on disk, not /tmp — /tmp is RAM-backed tmpfs here).
BIN_DIR="$HOME/.cache/wolf-ui-rune-bin/$(pwd | md5sum | cut -c1-12)"
mkdir -p "$BIN_DIR"
BIN="$BIN_DIR/wolf-ui-rune"
(
  flock 9
  cargo build --quiet
  cp /home/dev/.cache/wolf-ui-rune-target/debug/wolf-ui-rune "$BIN.new" && mv -f "$BIN.new" "$BIN"
) 9>/tmp/wolf-ui-rune-build.lock
exec "$BIN" "$@"
