#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
fixture="${repo_root}/dev/wolf/profiles.json"
temporary="$(mktemp)"
trap 'rm -f "${temporary}"' EXIT

curl --fail --silent --show-error \
  --unix-socket /tmp/sockets/wolf.sock \
  http://localhost/api/v1/profiles |
  jq . > "${temporary}"
cat "${temporary}" > "${fixture}"

echo "Captured dev/wolf/profiles.json from the dev Wolf; review the diff, then run mise run check."
