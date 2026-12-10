#!/usr/bin/env bash
# Build Wolf UI with the dev scenes and run it with the given arguments, for example
#   mise run scene -- --snap /tmp/wolf-ui.png --scene profiles --size 1280x720 --settle
# Worktrees may share one CARGO_TARGET_DIR (a Rune build is large), so the build and a copy of
# the binary run under one lock: a parallel build elsewhere can never swap the binary we run.
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "${repo_root}"

# Software Vulkan (lavapipe) for machines without a GPU, when set up there.
if [[ -f "${HOME}/.local/lavapipe/env.sh" ]]; then
  # shellcheck source=/dev/null
  . "${HOME}/.local/lavapipe/env.sh"
fi

target_dir="$(cargo metadata --format-version 1 --no-deps | jq -r .target_directory)"
bin_dir="${target_dir}/scene-bin/$(printf '%s' "${repo_root}" | md5sum | cut -c1-12)"
bin="${bin_dir}/wolf-ui"
mkdir -p "${bin_dir}"

(
  flock 9
  cargo build --quiet --locked --package wolf-ui --features dev-scenes
  cp "${target_dir}/debug/wolf-ui" "${bin}.new"
  mv -f "${bin}.new" "${bin}"
) 9>"${target_dir}/scene-build.lock"

exec "${bin}" "$@"
