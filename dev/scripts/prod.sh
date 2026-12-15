#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
render_node="${WOLF_RENDER_NODE:-/dev/dri/renderD128}"

for path in /dev/dri /dev/uinput /dev/uhid /run/udev; do
  if [[ ! -e "${path}" ]]; then
    echo "Production testing requires ${path}." >&2
    exit 1
  fi
done

if [[ ! -e "${render_node}" ]]; then
  echo "Production testing requires render node ${render_node}." >&2
  exit 1
fi

mise run image
WOLF_UP_PROD=1 bash "${repo_root}/dev/scripts/wolf-up.sh"

echo "Wolf production test environment is ready."
echo "Open Moonlight, add this host, pair it, and launch 'Wolf UI'."
echo "Use 'mise run wolf-logs' for pairing details and 'mise run wolf-down' when finished."
