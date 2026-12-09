#!/usr/bin/env bash
# Measure a Wolf UI container image under Wolf's OWN compositor (issue #45).
#
#   scripts/measure-wolf.sh <image> [label]
#
# Wolf does not run a desktop: it gives each Moonlight session a virtual
# compositor from gst-plugin-wayland-display (`waylanddisplaysrc`) and hands the
# app container only the Wayland socket. This harness reproduces that:
#
#   1. starts a sidecar container FROM THE RUNNING DEV WOLF IMAGE that runs the
#      same element with the same caps Wolf uses for a session
#      (`render_node=software` here, because no DRM node is exposed) and shares
#      its XDG_RUNTIME_DIR (`/tmp/sockets`, Wolf's own path) with the app;
#   2. launches the image exactly like Wolf does (entrypoint, WAYLAND_DISPLAY,
#      XDG_RUNTIME_DIR, the dev Wolf API socket) with no display server of its
#      own -- only the socket;
#   3. counts every frame the compositor produced, times first frame and first
#      visible-content frame, and keeps raw RGBx frames as PNG proof;
#   4. settles, then samples for 60 s: app PSS/RSS/threads per process, app
#      cgroup CPU, and the compositor process CPU/frames over the same window;
#   5. records the app_id / window state the app sends to the compositor
#      (WAYLAND_DEBUG) and writes markdown + artifacts under the proof dir.
#
# Usage:
#   scripts/measure-wolf.sh wolf-ui-next:dev dioxus-baseline
#   scripts/measure-wolf.sh wolf-ui-rune:dev rune-scaffold
# Env:
#   MEASURE_SECONDS=60            idle sampling window
#   MEASURE_SETTLE=15             seconds after first content frame before sampling
#   MEASURE_ID_SETTLE=5           seconds before ending the app_id/proof phase
#   MEASURE_OUT=...               proof dir (default /tmp/wolf-rune-proof/measure-wolf)
#   MEASURE_TIMEOUT=90            max seconds to wait for a frame
#   MEASURE_WOLF_CONTAINER=...    running dev Wolf container (default wolf-ui-next-dev-wolf-1)
#   MEASURE_WOLF_COMPOSITOR_IMAGE=... sidecar image (default wolf-ui-measure-wolf-compositor:dev)
#   MEASURE_REBUILD_COMPOSITOR=1  rebuild the sidecar even if it exists
#   MEASURE_XDG_RUNTIME_DIR=...   shared runtime dir (default /tmp/sockets)
#   MEASURE_WIDTH/HEIGHT/FPS      compositor caps (default 1920x1080@60)
#   MEASURE_RENDER_NODE=...       `software` or a DRM render node
#   MEASURE_RUST_LOG=...
#   MEASURE_APP_ENV="K=V K2=V2"   extra env for the app container (e.g. WOLF_UI_STARTUP_TRACE=4)
#   MEASURE_APP_HOME=/host/dir    bind-mount this host dir at /home/retro, as Wolf does with the
#                                 client's persistent app state folder (image cache runs)
#   MEASURE_PHASES="ids meter"    phases to run; "meter" alone with a short MEASURE_SECONDS is a
#                                 launch-timing run without WAYLAND_DEBUG
set -euo pipefail

IMAGE=${1:?usage: measure-wolf.sh <image> [label]}
LABEL=${2:-$(printf '%s' "$IMAGE" | tr '/:' '__')}
SECONDS_IDLE=${MEASURE_SECONDS:-60}
SETTLE=${MEASURE_SETTLE:-15}
ID_SETTLE=${MEASURE_ID_SETTLE:-5}
TIMEOUT=${MEASURE_TIMEOUT:-90}
# If the app submits frames but nothing ever appears in the compositor output,
# stop waiting for content this long after the first frame (Rune on the
# software ARGB shm path, see docs/measurements.md).
CONTENT_WAIT=${MEASURE_CONTENT_WAIT:-12}
# The software renderer's output buffer starts with a few uninitialised bytes and
# clears to black after ~5 s. Launch the app only after that, so the first lit
# pixel a capture sees is the app's and not compositor startup garbage.
COMP_WARMUP=${MEASURE_COMPOSITOR_WARMUP:-7}
OUT_DIR=${MEASURE_OUT:-/tmp/wolf-rune-proof/measure-wolf}
WOLF_CT=${MEASURE_WOLF_CONTAINER:-wolf-ui-next-dev-wolf-1}
COMP_IMAGE=${MEASURE_WOLF_COMPOSITOR_IMAGE:-wolf-ui-measure-wolf-compositor:dev}
XDG=${MEASURE_XDG_RUNTIME_DIR:-/tmp/sockets}
WIDTH=${MEASURE_WIDTH:-1920}
HEIGHT=${MEASURE_HEIGHT:-1080}
FPS=${MEASURE_FPS:-60}
RENDER_NODE=${MEASURE_RENDER_NODE:-software}
# With a real render node, hand /dev/dri to both containers like Wolf does for a GPU session.
GPU_ARGS=()
[ "$RENDER_NODE" != software ] && GPU_ARGS=(--device /dev/dri)
WOLF_SOCK="$XDG/wolf.sock"

REPO=$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)
mkdir -p "$OUT_DIR"

COMP_CT="wolf-wolfcomp-$$"
APP_CT="wolf-wolfapp-$$"
SOCKETS_TO_CLEAN=()
PHASE_CONTENT_FOUND=0
PHASE_FIRST_COMMIT_MS=""

log() { printf '== %s\n' "$*" >&2; }
now_ms() { date +%s%3N; }
elapsed() { awk -v a="$1" -v b="$2" 'BEGIN{printf "%.2f", (b-a)/1000}'; }

# Sockets are created by root inside the sidecar, so the unprivileged host
# cannot unlink them. Remove them from a throwaway container with the same
# mount instead.
remove_socket() {
  local s=$1
  [ -n "$s" ] || return 0
  docker run --rm -v "$XDG:$XDG" --entrypoint rm "$COMP_IMAGE" \
    -f "$XDG/$s" "$XDG/$s.lock" >/dev/null 2>&1 || true
}

cleanup() {
  docker rm -f "$APP_CT" "$COMP_CT" >/dev/null 2>&1 || true
  for s in "${SOCKETS_TO_CLEAN[@]:-}"; do
    remove_socket "$s"
  done
}
trap cleanup EXIT

# ---------- preconditions -------------------------------------------------

docker image inspect "$IMAGE" >/dev/null 2>&1 || {
  echo "image not found: $IMAGE (build it first, see docs/measurements.md)" >&2
  exit 1
}
docker inspect "$WOLF_CT" >/dev/null 2>&1 || {
  echo "dev Wolf container not found: $WOLF_CT (mise run wolf-up)" >&2
  exit 1
}
[ -S "$WOLF_SOCK" ] || log "WARNING: $WOLF_SOCK is missing; the app will render its offline/error state"

WOLF_IMAGE=$(docker inspect -f '{{.Config.Image}}' "$WOLF_CT")

if [ ! -d "$XDG" ]; then
  echo "XDG_RUNTIME_DIR $XDG does not exist" >&2
  exit 1
fi

if [ "${MEASURE_REBUILD_COMPOSITOR:-0}" = "1" ] || ! docker image inspect "$COMP_IMAGE" >/dev/null 2>&1; then
  log "building Wolf compositor sidecar $COMP_IMAGE from $WOLF_IMAGE"
  docker build --progress=plain \
    --build-arg "WOLF_IMAGE=$WOLF_IMAGE" \
    -f "$REPO/crates/wolf-ui-rune/scripts/measure-wolf-compositor.Dockerfile" \
    -t "$COMP_IMAGE" "$REPO" \
    > "$OUT_DIR/wolf-compositor-build.log" 2>&1 || {
      tail -40 "$OUT_DIR/wolf-compositor-build.log" >&2
      exit 1
    }
fi

if ! docker run --rm --entrypoint gst-inspect-1.0 "$COMP_IMAGE" waylanddisplaysrc >/dev/null 2>&1; then
  echo "sidecar image $COMP_IMAGE has no waylanddisplaysrc; rebuild it" >&2
  exit 1
fi

# Per-process memory/threads/CPU sample, run inside the app container.
snapshot() {
  docker exec "$1" sh -c '
    for d in /proc/[0-9]*; do
      pid=${d#/proc/}
      [ -r "$d/smaps_rollup" ] || continue
      comm=$(cat "$d/comm" 2>/dev/null) || continue
      pss=$(awk "/^Pss:/{print \$2; exit}" "$d/smaps_rollup" 2>/dev/null)
      rss=$(awk "/^Rss:/{print \$2; exit}" "$d/smaps_rollup" 2>/dev/null)
      th=$(awk "/^Threads:/{print \$2; exit}" "$d/status" 2>/dev/null)
      cpu_ns=$(awk "{s+=\$1} END{print s+0}" "$d"/task/*/schedstat 2>/dev/null)
      printf "%s|%s|%s|%s|%s|%s\n" "$pid" "$comm" "${pss:-0}" "${rss:-0}" "${th:-0}" "${cpu_ns:-0}"
    done
  '
}

# cgroup v2 CPU seconds consumed by a whole container over $2 seconds.
cpu_window_us() {
  docker exec "$1" sh -c '
    a=$(awk "/^usage_usec/{print \$2}" /sys/fs/cgroup/cpu.stat)
    sleep '"$2"'
    b=$(awk "/^usage_usec/{print \$2}" /sys/fs/cgroup/cpu.stat)
    echo $((b-a))
  '
}

container_running() {
  [ "$(docker inspect -f '{{.State.Running}}' "$1" 2>/dev/null)" = "true" ]
}

stop_containers() {
  docker stop -t 5 "$APP_CT" >/dev/null 2>&1 || true
  docker stop -t 10 "$COMP_CT" >/dev/null 2>&1 || true
  docker rm -f "$APP_CT" "$COMP_CT" >/dev/null 2>&1 || true
}

# Copy the app's submitted wl_shm pool out of the compositor (it owns the fd
# after the client closes its copy) and turn its first buffer into a PNG. This
# is the exact frame Rune/WebKit handed Wolf, independent of what the software
# renderer does with it.
dump_client_buffer() {
  local logs=$1 raw=$2
  local pick fd size
  pick=$(docker exec "$COMP_CT" sh -c '
    best=0; bestfd=
    for f in /proc/1/fd/*; do
      l=$(readlink "$f" 2>/dev/null || true)
      case "$l" in /memfd:*) s=$(stat -Lc %s "$f" 2>/dev/null || echo 0)
        if [ "$s" -gt "$best" ]; then best=$s; bestfd=$f; fi ;;
      esac
    done
    echo "$bestfd $best"
  ' 2>/dev/null || true)
  fd=${pick%% *}
  size=${pick##* }
  if [ -z "$fd" ] || [ -z "$size" ] || [ "$size" -lt 4096 ] 2>/dev/null; then
    log "no client shm memfd found in the compositor; skipping buffer dump"
    return 0
  fi
  docker exec "$COMP_CT" sh -c "cp '$fd' /tmp/client-shm.bin" 2>/dev/null || return 0
  docker cp "$COMP_CT:/tmp/client-shm.bin" "$raw/client-shm.bin" >/dev/null 2>&1 || return 0

  local geom
  geom=$(grep -oE 'create_buffer\(new id wl_buffer#[0-9]+, [0-9]+, [0-9]+, [0-9]+, [0-9]+, [0-9]+\)' "$logs/app.log" 2>/dev/null | tail -1 || true)
  if [ -z "$geom" ]; then
    log "no wl_shm create_buffer geometry in the app log; raw pool kept only"
    return 0
  fi
  local nums offset w h stride format
  nums=$(sed -E 's/.*, ([0-9]+), ([0-9]+), ([0-9]+), ([0-9]+), ([0-9]+)\)/\1 \2 \3 \4 \5/' <<<"$geom")
  read -r offset w h stride format <<<"$nums"
  log "client shm buffer: ${w}x${h} stride=$stride wl_shm_format=$format offset=$offset"
  {
    echo "{"
    echo "  \"source\": \"compositor-side memfd of the app's wl_shm pool\","
    echo "  \"pool_bytes\": $size,"
    echo "  \"buffer_offset\": $offset,"
    echo "  \"width\": $w, \"height\": $h, \"stride\": $stride,"
    echo "  \"wl_shm_format\": $format, \"format\": \"$([ "$format" = 0 ] && echo ARGB8888 || echo XRGB8888)\""
    echo "}"
  } > "$raw/client-shm.json"
  dd if="$raw/client-shm.bin" of="$raw/client-first.raw" bs=1 skip="$offset" count=$((stride * h)) 2>/dev/null || return 0
  convert -size "${w}x${h}" -depth 8 "rgba:$raw/client-first.raw" -alpha off \
    "$raw/client-submitted-frame.png" 2>/dev/null || true
  rm -f "$raw/client-first.raw"
}

# First wl_surface.attach(wl_buffer) minus the app's first Wayland protocol
# line: how long the app took from connecting to the compositor to handing it
# its first frame, from WAYLAND_DEBUG timestamps (same clock, no host clock
# assumptions).
first_client_commit_ms() {
  local log=$1 first_ts ts
  first_ts=$(grep -m1 -E '^\[ *[0-9]+\.[0-9]+\]' "$log" 2>/dev/null \
    | sed -E 's/^\[ *([0-9]+\.[0-9]+)\].*/\1/' || true)
  ts=$(grep -E '^\[ *[0-9]+\.[0-9]+\].* -> wl_surface#[0-9]+\.attach\(wl_buffer' "$log" 2>/dev/null \
    | head -1 | sed -E 's/^\[ *([0-9]+\.[0-9]+)\].*/\1/' || true)
  [ -n "$ts" ] && [ -n "$first_ts" ] || { echo ""; return 0; }
  # libwayland's WAYLAND_DEBUG stamps are monotonic milliseconds.
  awk -v a="$first_ts" -v b="$ts" 'BEGIN{printf "%.0f", b - a}'
}

# ---------- one app session under Wolf's compositor ----------------------

run_phase() {
  MODE=$1
  FRAMES="$OUT_DIR/frames-$LABEL-$MODE"
  RAW="$OUT_DIR/raw-$LABEL-$MODE"
  LOGS="$OUT_DIR/logs-$LABEL-$MODE"
  mkdir -p "$FRAMES" "$RAW" "$LOGS"
  rm -f "$FRAMES"/* "$RAW"/* 2>/dev/null || true

  local capture_every=5
  [ "$MODE" = ids ] && capture_every=1

  docker rm -f "$APP_CT" "$COMP_CT" >/dev/null 2>&1 || true

  log "[$MODE] starting Wolf compositor (${WIDTH}x${HEIGHT}@${FPS}, render-node=$RENDER_NODE)"
  docker run -d --name "$COMP_CT" "${GPU_ARGS[@]}" \
    --entrypoint python3 \
    -e XDG_RUNTIME_DIR="$XDG" \
    -e MEASURE_OUT=/frames \
    -e MEASURE_WIDTH="$WIDTH" \
    -e MEASURE_HEIGHT="$HEIGHT" \
    -e MEASURE_FPS="$FPS" \
    -e MEASURE_RENDER_NODE="$RENDER_NODE" \
    -e MEASURE_CAPTURE_EVERY="$capture_every" \
    -v "$XDG:$XDG" \
    -v "$FRAMES:/frames" \
    -v "$REPO/crates/wolf-ui-rune/scripts/measure-wolf-compositor.py:/usr/local/bin/measure-wolf-compositor.py:ro" \
    "$COMP_IMAGE" /usr/local/bin/measure-wolf-compositor.py >/dev/null

  local socket=""
  for _ in $(seq 1 300); do
    container_running "$COMP_CT" || break
    if [ -s "$FRAMES/socket" ]; then
      socket=$(sed -n 's/.*"wayland_display": "\([^"]*\)".*/\1/p' "$FRAMES/socket")
      [ -n "$socket" ] && break
    fi
    sleep 0.1
  done
  if [ -z "$socket" ]; then
    echo "[$MODE] compositor did not create a Wayland socket; logs:" >&2
    docker logs "$COMP_CT" >&2 || true
    exit 1
  fi
  SOCKETS_TO_CLEAN+=("$socket")
  log "[$MODE] Wolf compositor ready: WAYLAND_DISPLAY=$socket"
  docker logs "$COMP_CT" > "$LOGS/compositor-startup.log" 2>&1 || true

  # Let the software output settle to a fully black baseline first, so content
  # detection can attribute the first lit pixel to the app.
  log "[$MODE] warming the compositor for ${COMP_WARMUP}s"
  for _ in $(seq 1 $((COMP_WARMUP * 10 + 100))); do
    container_running "$COMP_CT" || break
    if [ -s "$FRAMES/stats.json" ]; then
      local e l
      e=$(sed -n 's/.*"elapsed_s": \([0-9.]*\).*/\1/p' "$FRAMES/stats.json")
      l=$(sed -n 's/.*"last_lit_fraction": \([0-9.]*\).*/\1/p' "$FRAMES/stats.json")
      if awk -v e="${e:-0}" -v w="$COMP_WARMUP" 'BEGIN{exit !(e >= w)}'; then
        if awk -v l="${l:-1}" 'BEGIN{exit !(l == 0)}'; then break; fi
      fi
    fi
    sleep 0.1
  done

  # Launch exactly like a Wolf app container: no compositor inside, only the
  # shared runtime dir + WAYLAND_DISPLAY (plus Wolf's API socket).
  local extra_env=()
  [ "$MODE" = ids ] && extra_env+=(-e WAYLAND_DEBUG=1)
  local kv
  for kv in ${MEASURE_APP_ENV:-}; do extra_env+=(-e "$kv"); done
  [ -n "${MEASURE_APP_HOME:-}" ] && extra_env+=(-v "$MEASURE_APP_HOME:/home/retro")
  log "[$MODE] launching $IMAGE"
  local t0 t0_ns
  t0_ns=$(date +%s%N)
  printf '%s\n' "$t0_ns" > "$FRAMES/app-start.tmp"
  mv "$FRAMES/app-start.tmp" "$FRAMES/app-start"
  t0=$((t0_ns / 1000000))
  docker run -d --name "$APP_CT" "${GPU_ARGS[@]}" \
    -e UNAME=root \
    -e PUID=0 \
    -e PGID=0 \
    -e XDG_RUNTIME_DIR="$XDG" \
    -e WAYLAND_DISPLAY="$socket" \
    -e WOLF_SOCKET_PATH="$WOLF_SOCK" \
    -e RUST_LOG="${MEASURE_RUST_LOG:-wolf_ui=info,wolf_ui_rune=info,wolf_api=debug}" \
    -e RUNE_READY_DIR=/tmp/rune-ready \
    "${extra_env[@]}" \
    -v "$XDG:$XDG" \
    "$IMAGE" >/dev/null

  local t_first="" t_content=""
  while true; do
    local now
    now=$(now_ms)
    [ $((now - t0)) -gt $((TIMEOUT * 1000)) ] && break
    if ! container_running "$APP_CT"; then
      echo "[$MODE] app container exited before a frame; logs:" >&2
      docker logs "$APP_CT" >&2 || true
      exit 1
    fi
      if [ -s "$FRAMES/stats.json" ]; then
        local ff fc
        ff=$(sed -n 's/.*"first_frame_after_start_wall_ns": \([0-9]*\).*/\1/p' "$FRAMES/stats.json")
        fc=$(sed -n 's/.*"first_content_after_start_wall_ns": \([0-9]*\).*/\1/p' "$FRAMES/stats.json")
        # The compositor reports epoch nanoseconds; the shell compares ms.
        [ -n "$ff" ] && ff=$((ff / 1000000))
        [ -n "$fc" ] && fc=$((fc / 1000000))
        [ -n "$ff" ] && t_first=$ff
        [ -n "$fc" ] && t_content=$fc
        [ -n "$t_content" ] && break
        if [ -n "$t_first" ] && [ $((now - t_first)) -gt $((CONTENT_WAIT * 1000)) ]; then
          log "[$MODE] no visible content ${CONTENT_WAIT}s after the first frame; continuing"
          break
        fi
      fi
    sleep 0.1
  done

  # When the container's entrypoint started, to split docker overhead from app start.
  docker inspect -f '{{.State.StartedAt}}' "$APP_CT" > "$LOGS/container-started-at" 2>/dev/null || true
  printf '%s\n' "$t0_ns" > "$LOGS/app-start-ns"
  # stats.json is rewritten once a second: content can land in the same write as the first frame.
  [ -z "$t_first" ] && [ -n "$t_content" ] && t_first=$t_content
  local first_pretty="n/a" content_pretty="n/a"
  PHASE_CONTENT_FOUND=0
  [ -n "$t_first" ] && first_pretty="$(elapsed "$t0" "$t_first") s"
  if [ -n "$t_content" ]; then
    content_pretty="$(elapsed "$t0" "$t_content") s"
    PHASE_CONTENT_FOUND=1
  fi
  log "[$MODE] first frame ${first_pretty}, first visible content ${content_pretty}"

  if [ -z "$t_first" ]; then
    log "[$MODE] WARNING: no compositor frame at all; aborting phase"
    docker logs "$APP_CT" > "$LOGS/app.log" 2>&1 || true
    docker logs "$COMP_CT" > "$LOGS/compositor.log" 2>&1 || true
    return 1
  fi
  [ -n "$t_content" ] || log "[$MODE] WARNING: no visible app content in the compositor output (the app may render but not composite; see the client shm capture)"

  if [ "$MODE" = ids ]; then
    log "[$MODE] holding ${ID_SETTLE}s for the app_id / window proofs"
    sleep "$ID_SETTLE"
    snapshot "$APP_CT" > "$RAW/sample-ids.tsv"
    docker logs "$APP_CT" > "$LOGS/app.log" 2>&1 || true
    docker logs "$COMP_CT" > "$LOGS/compositor.log" 2>&1 || true
    PHASE_FIRST_COMMIT_MS=$(first_client_commit_ms "$LOGS/app.log" "$t0")
    dump_client_buffer "$LOGS" "$RAW"
    convert_frames "$FRAMES" "$WIDTH" "$HEIGHT"
    stop_containers
    remove_socket "$socket"
    write_phase_md ids "$t0" "$t_first" "$t_content" "" "" "" "" "$socket"
    return 0
  fi

  # ---------- settle and sample ------------------------------------------
  snapshot "$APP_CT" > "$RAW/sample-startup.tsv"
  log "[$MODE] settling ${SETTLE}s before sampling"
  sleep "$SETTLE"
  snapshot "$APP_CT" > "$RAW/sample-settled.tsv"

  local comp_stat_before comp_stat_after
  comp_stat_before=$(cat "$FRAMES/stats.json")
  local wall0 wall1 app_us comp_us
  wall0=$(now_ms)
  # One exec per container for the whole window; runs concurrently so both
  # numbers cover the same wall-clock interval.
  cpu_window_us "$APP_CT" "$SECONDS_IDLE" > "$RAW/app-cpu-us.txt" &
  local app_pid=$!
  cpu_window_us "$COMP_CT" "$SECONDS_IDLE" > "$RAW/compositor-cpu-us.txt" &
  local comp_pid=$!
  wait "$app_pid" "$comp_pid"
  wall1=$(now_ms)
  local wall_ms=$((wall1 - wall0))
  app_us=$(cat "$RAW/app-cpu-us.txt")
  comp_us=$(cat "$RAW/compositor-cpu-us.txt")
  comp_stat_after=$(cat "$FRAMES/stats.json")

  snapshot "$APP_CT" > "$RAW/sample-final.tsv"
  snapshot "$COMP_CT" > "$RAW/compositor-sample-final.tsv"
  docker logs "$APP_CT" > "$LOGS/app.log" 2>&1 || true
  docker logs "$COMP_CT" > "$LOGS/compositor.log" 2>&1 || true
  convert_frames "$FRAMES" "$WIDTH" "$HEIGHT"

  stop_containers
  remove_socket "$socket"

  write_phase_md meter "$t0" "$t_first" "$t_content" \
    "$wall_ms" "$app_us" "$comp_us" \
    "$(frames_delta "$comp_stat_before" "$comp_stat_after")" "$socket"
}

frames_delta() {
  local before=$1 after=$2 f0 f1 e0 e1
  f0=$(sed -n 's/.*"frames": \([0-9]*\).*/\1/p' <<<"$before" | head -1)
  f1=$(sed -n 's/.*"frames": \([0-9]*\).*/\1/p' <<<"$after" | head -1)
  e0=$(sed -n 's/.*"elapsed_s": \([0-9.]*\).*/\1/p' <<<"$before" | head -1)
  e1=$(sed -n 's/.*"elapsed_s": \([0-9.]*\).*/\1/p' <<<"$after" | head -1)
  awk -v f0="${f0:-0}" -v f1="${f1:-0}" -v e0="${e0:-0}" -v e1="${e1:-0}" 'BEGIN {
    df = f1 - f0; de = e1 - e0;
    printf "%.0f %.3f %.2f", df, de, (de > 0 ? df/de : 0)
  }'
}

# Convert the compositor's raw RGBx frames to PNG. ImageMagick treats `rgba:`
# as 4 bytes/pixel, so RGBx maps directly; -alpha off keeps the RGB values.
convert_frames() {
  local frames=$1 w=$2 h=$3
  for f in "$frames"/frame-*.raw; do
    [ -e "$f" ] || continue
    convert -size "${w}x${h}" -depth 8 "rgba:$f" -alpha off "${f%.raw}.png"
    rm -f "$f"
  done
}

# ---------- markdown report ---------------------------------------------

write_phase_md() {
  local mode=$1 t0=$2 t_first=$3 t_content=$4 wall_ms=$5 app_us=$6 comp_us=$7 frames_info=$8 socket=$9
  local md="$OUT_DIR/measure-wolf-$LABEL-$mode.md"
  local img_size bin_size
  img_size=$(docker image inspect -f '{{.Size}}' "$IMAGE")
  bin_size=$(docker run --rm --entrypoint stat "$IMAGE" -c %s /opt/wolf-ui/wolf-ui 2>/dev/null || echo 0)

  {
    echo "## Measurement (Wolf compositor, $mode): \`$IMAGE\` ($LABEL)"
    echo
    echo "| item | value |"
    echo "| --- | --- |"
    echo "| compositor | \`gst-plugin-wayland-display\` \`waylanddisplaysrc\` from the dev Wolf image ($(docker inspect -f '{{.Image}}' "$WOLF_CT" | cut -c8-19)…) |"
    echo "| caps | ${WIDTH}x${HEIGHT}@${FPS}, render-node=$RENDER_NODE |"
    echo "| WAYLAND_DISPLAY | $socket |"
    echo "| app_id / fullscreen | see \`$OUT_DIR/logs-$LABEL-ids/app.log\` (WAYLAND_DEBUG) |"
    echo "| image size | $((img_size / 1048576)) MiB ($img_size bytes) |"
    echo "| release binary | $((bin_size / 1048576)) MiB ($bin_size bytes) |"
    echo "| launch → first compositor frame after app start | ${t_first:+$(elapsed "$t0" "$t_first") s} |"
    if [ "$PHASE_CONTENT_FOUND" = 1 ]; then
      echo "| launch → first visible content | $(elapsed "$t0" "$t_content") s |"
    else
      echo "| launch → first visible content | n/a (app content not present in the compositor output; see \`raw-$LABEL-ids/client-submitted-frame.png\`) |"
    fi
    if [ -n "${PHASE_FIRST_COMMIT_MS:-}" ]; then
      echo "| app's first Wayland connect → first wl_surface.attach(wl_buffer) | $(awk -v ms="$PHASE_FIRST_COMMIT_MS" 'BEGIN{printf "%.2f", ms/1000}') s |"
    fi
    echo "| client shm frame | \`$OUT_DIR/raw-$LABEL-ids/client-submitted-frame.png\` (the buffer the app handed the compositor) |"
    echo
  } > "$md"

  if [ "$mode" = meter ]; then
    local df fps
    read -r df _ fps <<<"$frames_info"
    local app_s comp_s
    app_s=$(awk -v us="$app_us" 'BEGIN{printf "%.3f", us/1000000}')
    comp_s=$(awk -v us="$comp_us" 'BEGIN{printf "%.3f", us/1000000}')
    {
      echo "| item | value |"
      echo "| --- | --- |"
      echo "| idle sampling window | $(awk -v ms="$wall_ms" 'BEGIN{printf "%.1f", ms/1000}') s |"
      echo "| app container CPU while idle | ${app_s} s ($(awk -v u="$app_s" -v ms="$wall_ms" 'BEGIN{printf "%.2f", u*1000/ms*100}')% of one core) |"
      echo "| Wolf compositor CPU while app idle | ${comp_s} s ($(awk -v u="$comp_s" -v ms="$wall_ms" 'BEGIN{printf "%.2f", u*1000/ms*100}')% of one core) |"
      echo "| compositor CPU per produced frame | $(awk -v c="$comp_s" -v f="${df:-0}" 'BEGIN{if (f>0) printf "%.2f", c/f*1000; else print "n/a"}') ms |"
      echo "| frames produced in window | ${df:-n/a} ($(awk -v f="${fps:-0}" 'BEGIN{printf "%.2f", f}') fps) |"
      echo
    } >> "$md"

    # Per-process aggregate, same shape as scripts/measure.sh.
    local raw="$OUT_DIR/raw-$LABEL-$mode"
    awk -F'|' -v wall_ms="$wall_ms" \
        -v first="$raw/sample-settled.tsv" -v last="$raw/sample-final.tsv" '
      FILENAME == first { cpu0[$1] = $6 }
      FILENAME == last {
        if ($2 == "bash" || $2 == "sh" || $2 == "awk" || $2 == "tr" || $2 == "cat" || $2 == "sleep" || $2 == "jq" || $2 == "date") next
        pss[$1] = $3; rss[$1] = $4; th[$1] = $5; name[$1] = $2; seen[$1] = 1
        used_ns = $6 - (cpu0[$1] + 0); if (used_ns < 0) used_ns = 0
        cpu_pct[$1] = (wall_ms > 0) ? used_ns / 1000000 / wall_ms * 100 : 0
        tot_pss += $3; tot_rss += $4; tot_th += $5
      }
      END {
        printf "|**total** | | **%.1f** | **%.1f** | **%d** | |\n", tot_pss/1024, tot_rss/1024, tot_th
        for (p in seen) printf "| %s | %s | %.1f | %.1f | %d | %.3f |\n", name[p], p, pss[p]/1024, rss[p]/1024, th[p], cpu_pct[p]
      }
    ' "$raw/sample-settled.tsv" "$raw/sample-final.tsv" > "$raw/process-rows.md"
    {
      echo "### App processes (end of window)"
      echo
      echo "| process | pid | PSS MiB | RSS MiB | threads | CPU % of one core |"
      echo "| --- | ---: | ---: | ---: | ---: | ---: |"
      tail -n +2 "$raw/process-rows.md" | sort -t'|' -k3 -nr
      head -1 "$raw/process-rows.md"
      echo
    } >> "$md"

    local comp_rows
    comp_rows=$(awk -F'|' '
      $2=="bash"||$2=="sh"||$2=="awk"||$2=="cat"||$2=="sleep" { next }
      { printf "| %s | %s | %.1f | %.1f | %d |\n", $2, $1, $3/1024, $4/1024, $5 }
    ' "$raw/compositor-sample-final.tsv")
    {
      echo "### Wolf compositor process (not in the app's totals)"
      echo
      echo "| process | pid | PSS MiB | RSS MiB | threads |"
      echo "| --- | ---: | ---: | ---: | ---: |"
      echo "$comp_rows"
      echo
    } >> "$md"
  fi

  # app_id / fullscreen / buffer facts from the ids phase (the only phase that
  # runs the app with WAYLAND_DEBUG=1).
  local idslog="$OUT_DIR/logs-$LABEL-ids/app.log"
  if [ -s "$idslog" ]; then
    local app_ids fullscreen configures buffer
    app_ids=$(grep -o 'set_app_id("[^"]*")' "$idslog" 2>/dev/null | sort -u | tr '\n' ' ' || true)
    fullscreen=$(grep -cE 'set_fullscreen\(|set_maximized\(|set_tiled\(' "$idslog" || true)
    configures=$(grep -oE 'xdg_toplevel[#@][0-9]+\.configure\([0-9]+, [0-9]+, .*\)' "$idslog" 2>/dev/null | tail -3 | tr '\n' '; ' || true)
    buffer=$(grep -oE 'create_buffer\(new id wl_buffer#[0-9]+, [0-9]+, [0-9]+, [0-9]+, [0-9]+, [0-9]+\)' "$idslog" 2>/dev/null | tail -1 || true)
    {
      echo "### Window facts from the app's Wayland session (ids phase)"
      echo
      echo "| item | value |"
      echo "| --- | --- |"
      echo "| app_id requests | \`${app_ids:-none}\` |"
      echo "| set_fullscreen/set_maximized/set_tiled calls | ${fullscreen:-0} |"
      echo "| last xdg_toplevel.configure | \`${configures:-none}\` |"
      echo "| wl_shm create_buffer geometry | \`${buffer:-none}\` |"
      echo
    } >> "$md"
  fi

  echo "Artifacts: \`$OUT_DIR/frames-$LABEL-$mode/\` (PNG + frames.json), \`$OUT_DIR/raw-$LABEL-$mode/\`, \`$OUT_DIR/logs-$LABEL-$mode/\`." >> "$md"
  cat "$md"
  log "wrote $md"
}

# ---------- go ------------------------------------------------------------

log "Wolf image: $WOLF_IMAGE (from $WOLF_CT)"

for phase in ${MEASURE_PHASES:-ids meter}; do
  run_phase "$phase"
done

log "done: $OUT_DIR"
