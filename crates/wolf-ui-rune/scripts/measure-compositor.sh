#!/usr/bin/env bash
# Entrypoint for the measurement compositor sidecar (scripts/measure.sh).
# Starts a session bus on the shared XDG_RUNTIME_DIR (WebKit needs one) and
# hands the container over to headless sway.
set -euo pipefail

mkdir -p /run/xdg
chmod 700 /run/xdg
dbus-daemon --session --address=unix:path=/run/xdg/bus --fork --nopidfile >/dev/null

exec sway --unsupported-gpu -c /etc/sway/measure.conf
