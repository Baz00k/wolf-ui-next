#!/usr/bin/env bash
# SECONDARY harness: measure a Wolf UI container image under sway headless.
#
# This is not Wolf's compositor. Use scripts/measure-wolf.sh for the primary
# numbers (the real waylanddisplaysrc compositor Wolf gives a session). This
# script is kept as a desktop-like comparison: wlroots + server-side
# decorations + pixman, where Rune renders XRGB8888 and every window is forced
# fullscreen.
#
# Measure a Wolf UI container image without Moonlight/Wolf's compositor.
#
#   scripts/measure.sh <image> [label]
#
# What it does:
#   1. starts a headless Wayland compositor SIDECAR (sway, wlroots headless
#      backend, pixman renderer) sharing an XDG_RUNTIME_DIR volume with the app;
#   2. starts the image exactly like Wolf would (its entrypoint, WAYLAND_DISPLAY,
#      XDG_RUNTIME_DIR) with the dev Wolf API socket mounted at /tmp/sockets;
#   3. times launch -> first mapped window and launch -> first frame with
#      visible content (screencopy polled from the compositor side, so the
#      measured container never runs the sampling tools);
#   4. lets the UI settle, then samples for 60 s: PSS/RSS/threads per process,
#      whole-container CPU seconds from cgroup cpu.stat, CPU per process;
#   5. prints a markdown table and writes it plus raw samples and frames under
#      the proof directory.
#
# The compositor is deliberately NOT inside the measured container: its memory
# and CPU would otherwise pollute the totals. It mirrors production, where Wolf
# owns the compositor and the app container only gets the Wayland socket.
#
# Usage:
#   scripts/measure.sh wolf-ui-next:dev dioxus-baseline
#   scripts/measure.sh wolf-ui-rune:dev rune-scaffold
# Env:
#   MEASURE_SECONDS=60   idle sampling window
#   MEASURE_SETTLE=15    seconds after the first content frame before sampling
#   MEASURE_OUT=...      proof directory (default /tmp/wolf-rune-proof/measure)
#   MEASURE_TIMEOUT=90   max seconds to wait for a window/frame
set -euo pipefail

IMAGE=${1:?usage: measure.sh <image> [label]}
LABEL=${2:-$(printf '%s' "$IMAGE" | tr '/:' '__')}
SECONDS_IDLE=${MEASURE_SECONDS:-60}
SETTLE=${MEASURE_SETTLE:-15}
TIMEOUT=${MEASURE_TIMEOUT:-90}
OUT_DIR=${MEASURE_OUT:-/tmp/wolf-rune-proof/measure}
COMP_IMAGE=${MEASURE_COMPOSITOR_IMAGE:-wolf-ui-measure-compositor:dev}
COMP_CT="wolf-measure-comp-$$"
APP_CT="wolf-measure-app-$$"
# A named volume keeps the runtime dir root-owned inside the containers (GLib
# warns when XDG_RUNTIME_DIR belongs to another uid) and is removed afterwards.
VOL="wolf-measure-xdg-$$"
SOCK=/tmp/sockets/wolf.sock
SAMPLE_EVERY=5

REPO=$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)
FRAMES="$OUT_DIR/frames-$LABEL"
RAW="$OUT_DIR/raw-$LABEL"
mkdir -p "$OUT_DIR" "$FRAMES" "$RAW"

cleanup() {
  docker rm -f "$APP_CT" "$COMP_CT" >/dev/null 2>&1 || true
  docker volume rm "$VOL" >/dev/null 2>&1 || true
}
trap cleanup EXIT

now_ms() { date +%s%3N; }
elapsed() { awk -v a="$1" -v b="$2" 'BEGIN{printf "%.2f", (b-a)/1000}'; }

log() { printf '== %s\n' "$*" >&2; }

# ---------- preconditions -------------------------------------------------

docker image inspect "$IMAGE" >/dev/null 2>&1 || {
  echo "image not found: $IMAGE (build it first, see docs/measurements.md)" >&2
  exit 1
}

if [ ! -S "$SOCK" ]; then
  log "WARNING: $SOCK is missing; the app will render its offline/error state"
fi

if ! docker image inspect "$COMP_IMAGE" >/dev/null 2>&1; then
  log "building compositor sidecar image $COMP_IMAGE"
  docker build --progress=plain \
    -f "$REPO/crates/wolf-ui-rune/scripts/measure-compositor.Dockerfile" \
    -t "$COMP_IMAGE" "$REPO"
fi

docker rm -f "$APP_CT" "$COMP_CT" >/dev/null 2>&1 || true
docker volume create "$VOL" >/dev/null

# ---------- headless compositor ------------------------------------------

log "starting headless compositor"
docker run -d --name "$COMP_CT" \
  -e UNAME=root \
  -v "$VOL:/run/xdg" \
  -v "$FRAMES:/frames" \
  "$COMP_IMAGE" >/dev/null

for _ in $(seq 1 100); do
  WS=$(docker exec "$COMP_CT" sh -c 'ls /run/xdg/wayland-* 2>/dev/null | grep -v "\.lock$" | head -1' || true)
  [ -n "$WS" ] && break
  sleep 0.1
done
[ -n "${WS:-}" ] || { echo "compositor did not create a Wayland socket" >&2; docker logs "$COMP_CT" >&2; exit 1; }
WAYLAND_SOCKET=$(basename "$WS")
log "compositor ready: WAYLAND_DISPLAY=$WAYLAND_SOCKET"

sway() { docker exec "$COMP_CT" sh -c "XDG_RUNTIME_DIR=/run/xdg SWAYSOCK=/run/xdg/sway.socket swaymsg $*" 2>/dev/null; }

# ---------- launch the app ----------------------------------------------

# Docker's default entrypoint (/entrypoint.sh) is what Wolf app containers use.
# `RUNE_READY_DIR` makes Rune report ready_ms (process start -> on_ready return).
log "launching $IMAGE as $APP_CT"
T0=$(now_ms)
docker run -d --name "$APP_CT" \
  -e UNAME=root \
  -e PUID=0 \
  -e PGID=0 \
  -v "$VOL:/run/xdg" \
  -v /tmp/sockets:/tmp/sockets:ro \
  -e XDG_RUNTIME_DIR=/run/xdg \
  -e WAYLAND_DISPLAY="$WAYLAND_SOCKET" \
  -e DBUS_SESSION_BUS_ADDRESS=unix:path=/run/xdg/bus \
  -e WOLF_SOCKET_PATH="$SOCK" \
  -e RUST_LOG="${MEASURE_RUST_LOG:-wolf_ui=info,wolf_ui_rune=info,wolf_api=debug}" \
  -e RUNE_READY_DIR=/tmp/rune-ready \
  "$IMAGE" >/dev/null

# Different containers mean different PID namespaces, so sway reports pid 0
# for the app's xdg_toplevel. Rune also leaves app_id unset, so count any
# mapped xdg_shell toplevel instead.
window_count() {
  sway -t get_tree -r | jq '[.. | objects | select(.type? == "con" and ((.shell? // "") != ""))] | length'
}

wait_container() {
  if [ "$(docker inspect -f '{{.State.Running}}' "$APP_CT" 2>/dev/null)" != "true" ]; then
    echo "app container exited before first frame; logs:" >&2
    docker logs "$APP_CT" >&2 || true
    exit 1
  fi
}

# First mapped window.
T_WINDOW=""
while true; do
  T=$(now_ms)
  [ $((T - T0)) -gt $((TIMEOUT * 1000)) ] && break
  N=$(window_count 2>/dev/null || echo 0)
  if [ "${N:-0}" -ge 1 ]; then T_WINDOW=$T; break; fi
  wait_container
  sleep 0.05
done
[ -n "$T_WINDOW" ] || { echo "no window mapped within ${TIMEOUT}s" >&2; docker logs "$APP_CT" >&2; exit 1; }

# First frame with visible content. grim + ImageMagick run in the compositor
# sidecar; the host only inspects the PNG, so the app container's process list
# stays exactly what the app runs.
T_FRAME=""
FRAME_PNG="$FRAMES/first-frame.png"
while true; do
  T=$(now_ms)
  [ $((T - T0)) -gt $((TIMEOUT * 1000)) ] && break
  if docker exec "$COMP_CT" sh -c "XDG_RUNTIME_DIR=/run/xdg WAYLAND_DISPLAY=$WAYLAND_SOCKET grim -o HEADLESS-1 /frames/.probe.png" 2>/dev/null \
    && [ -s "$FRAMES/.probe.png" ]; then
    # Fraction of pixels brighter than 5% grey: an empty/black surface is 0.
    # 0.0001 = ~92 pixels at 720p, enough to catch a single line of placeholder
    # text but far above screencopy noise.
    LIT=$(convert "$FRAMES/.probe.png" -colorspace gray -threshold 5% -format '%[fx:mean]' info: 2>/dev/null || echo 0)
    if awk -v v="${LIT:-0}" 'BEGIN{exit !(v > 0.0001)}'; then
      # Timestamp after the capture that saw content, so the number is an
      # upper bound on the real frame: resolution ~= one grim round trip.
      T_FRAME=$(now_ms)
      mv "$FRAMES/.probe.png" "$FRAME_PNG" 2>/dev/null || true
      break
    fi
  fi
  wait_container
  sleep 0.05
done
if [ -z "$T_FRAME" ]; then
  # A legitimately empty/black screen (early scaffold) is still measurable.
  log "WARNING: no visible content within ${TIMEOUT}s; continuing with window-map timing"
  docker exec "$COMP_CT" sh -c "XDG_RUNTIME_DIR=/run/xdg WAYLAND_DISPLAY=$WAYLAND_SOCKET grim -o HEADLESS-1 /frames/first-frame.png" >/dev/null 2>&1 || true
  T_FRAME_PRETTY="n/a (window maps but renders no visible content)"
else
  T_FRAME_PRETTY="$(elapsed "$T0" "$T_FRAME") s"
fi
log "window mapped at $(elapsed "$T0" "$T_WINDOW")s, first content at ${T_FRAME_PRETTY:-n/a}"

# Rune's own readiness file: process start -> on_ready returned.
READY_JSON=$(docker exec "$APP_CT" sh -c 'cat /tmp/rune-ready/* 2>/dev/null' || true)
OFFLINE=$(docker exec "$APP_CT" sh -c 'test -S /tmp/sockets/wolf.sock && echo no || echo yes' || echo yes)

# ---------- settle, then sample -----------------------------------------

# Memory is sampled at three points; the CPU window between the last two runs
# as ONE docker exec that only sleeps, so the sampling itself cannot inflate
# the idle CPU number (forking an awk per process/thread did, measurably).
snapshot() {
  docker exec "$APP_CT" sh -c '
    for d in /proc/[0-9]*; do
      pid=${d#/proc/}
      [ -r "$d/smaps_rollup" ] || continue
      comm=$(cat "$d/comm" 2>/dev/null) || continue
      pss=$(awk "/^Pss:/{print \$2; exit}" "$d/smaps_rollup" 2>/dev/null)
      rss=$(awk "/^Rss:/{print \$2; exit}" "$d/smaps_rollup" 2>/dev/null)
      th=$(awk "/^Threads:/{print \$2; exit}" "$d/status" 2>/dev/null)
      # /proc/<pid>/schedstat is the main thread only: sum every thread.
      cpu_ns=$(awk "{s+=\$1} END{print s+0}" "$d"/task/*/schedstat 2>/dev/null)
      printf "%s|%s|%s|%s|%s|%s\n" "$pid" "$comm" "${pss:-0}" "${rss:-0}" "${th:-0}" "${cpu_ns:-0}"
    done
  '
}

# Right after the first content frame, before settling: the startup high-water
# mark (WebKit caches pages there, Rune still holds spare layouts).
snapshot > "$RAW/sample-startup.tsv"

log "settling ${SETTLE}s before sampling"
sleep "$SETTLE"
wait_container
snapshot > "$RAW/sample-settled.tsv"

# Idle CPU: exactly one exec for the whole window. cgroup cpu.stat includes
# every thread and helper process in the container.
S0=$(now_ms)
CPU_US=$(docker exec "$APP_CT" sh -c '
  a=$(awk "/^usage_usec/{print \$2}" /sys/fs/cgroup/cpu.stat)
  sleep '"$SECONDS_IDLE"'
  b=$(awk "/^usage_usec/{print \$2}" /sys/fs/cgroup/cpu.stat)
  echo $((b-a))
')
S1=$(now_ms)
WALL_MS=$((S1 - S0))
snapshot > "$RAW/sample-final.tsv"
docker logs "$APP_CT" > "$RAW/app.log" 2>&1 || true
docker exec "$COMP_CT" sh -c "XDG_RUNTIME_DIR=/run/xdg WAYLAND_DISPLAY=$WAYLAND_SOCKET grim -o HEADLESS-1 /frames/settled.png" >/dev/null 2>&1 || true

# ---------- report ------------------------------------------------------

IMG_ID=$(docker image inspect -f '{{.Id}}' "$IMAGE" | cut -c8-19)
IMG_SIZE=$(docker image inspect -f '{{.Size}}' "$IMAGE")
IMG_SIZE_MIB=$(awk -v b="$IMG_SIZE" 'BEGIN{printf "%.0f", b/1048576}')
IMG_LINE=$(docker images --format '{{.Repository}}:{{.Tag}} {{.ID}} {{.Size}}' | awk -v i="$IMAGE" '$1==i')

awk -F'|' -v out="$RAW/process-summary.tsv" '
  BEGIN { print "pid\tcomm\tpss_kb\trss_kb\tthreads\tcpu_ns" }
  { print $1"\t"$2"\t"$3"\t"$4"\t"$5"\t"$6 }
' "$RAW/sample-final.tsv" > "$RAW/process-summary.tsv"

# Aggregate: final PSS/RSS/threads, CPU consumed per process over the window.
awk -F'|' -v wall_ms="$WALL_MS" \
    -v first="$RAW/sample-settled.tsv" -v last="$RAW/sample-final.tsv" '
  FILENAME == first { cpu0[$1] = $6 }
  FILENAME == last {
    if ($2 == "bash" || $2 == "sh" || $2 == "awk" || $2 == "tr" || $2 == "cat" || $2 == "sleep" || $2 == "jq") next
    pss[$1] = $3; rss[$1] = $4; th[$1] = $5; name[$1] = $2; seen[$1] = 1
    used_ns = $6 - (cpu0[$1] + 0)
    # Threads that exit during the window take their schedstat with them.
    if (used_ns < 0) used_ns = 0
    cpu_pct[$1] = (wall_ms > 0) ? used_ns / 1000000 / wall_ms * 100 : 0
    tot_pss += $3; tot_rss += $4; tot_th += $5; tot_cpu += used_ns
  }
  END {
    printf "PROCESSES\t%d\nTOTAL_PSS_KB\t%d\nTOTAL_RSS_KB\t%d\nTOTAL_THREADS\t%d\n" , length(seen), tot_pss, tot_rss, tot_th
    printf "PROCESS_CPU_S\t%.3f\n", tot_cpu / 1e9
    printf "-----\n"
    for (p in seen) printf "%s\t%s\t%.1f\t%.1f\t%d\t%.3f\n", name[p], p, pss[p]/1024, rss[p]/1024, th[p], cpu_pct[p]
  }
' "$RAW/sample-settled.tsv" "$RAW/sample-final.tsv" > "$RAW/aggregate.txt"

# Cgroup CPU over the whole sampling window (includes every process + threads).
CGROUP_CPU_S=$(awk -v us="${CPU_US:-0}" 'BEGIN{printf "%.3f", us/1000000}')
CGROUP_PCT=$(awk -v c="$CGROUP_CPU_S" -v ms="$WALL_MS" 'BEGIN{printf "%.2f", c*1000/ms*100}')

# Peak total PSS across the window.
PEAK_PSS_KB=$(awk -F'|' '
  FNR == 1 { if (s > max) max = s; s = 0 }
  $2=="bash"||$2=="sh"||$2=="awk"||$2=="tr"||$2=="cat"||$2=="sleep" { next }
  { s += $3 }
  END { if (s > max) max = s; printf "%d", max }
' "$RAW"/sample-*.tsv)

NPROC=$(awk -F'\t' '$1=="PROCESSES"{print $2}' "$RAW/aggregate.txt")
TOT_PSS=$(awk -F'\t' '$1=="TOTAL_PSS_KB"{print $2}' "$RAW/aggregate.txt")
TOT_RSS=$(awk -F'\t' '$1=="TOTAL_RSS_KB"{print $2}' "$RAW/aggregate.txt")
TOT_TH=$(awk -F'\t' '$1=="TOTAL_THREADS"{print $2}' "$RAW/aggregate.txt")

CORES=$(nproc)
MD="$OUT_DIR/measure-$LABEL.md"
{
  echo "## Measurement: \`$IMAGE\` ($LABEL)"
  echo
  echo "| item | value |"
  echo "| --- | --- |"
  echo "| image | \`$IMG_LINE\` |"
  echo "| image id | \`sha256:$IMG_ID…\` |"
  echo "| image size | ${IMG_SIZE_MIB} MiB (${IMG_SIZE} bytes) |"
  echo "| launch → first mapped window | $(elapsed "$T0" "$T_WINDOW") s |"
  echo "| launch → first frame with visible content | ${T_FRAME_PRETTY:-n/a} |"
  [ -n "$READY_JSON" ] && echo "| Rune ready signal (\`ready_ms\`, process start → on_ready) | $READY_JSON |"
  echo "| Wolf API socket mounted | $([ "$OFFLINE" = no ] && echo yes || echo no) |"
  echo "| settle before sampling | ${SETTLE} s |"
  echo "| idle sampling window | $(awk -v ms="$WALL_MS" 'BEGIN{printf "%.1f", ms/1000}') s |"
  echo "| processes counted | $NPROC |"
  echo "| total PSS (all processes) | $(awk -v k="$TOT_PSS" 'BEGIN{printf "%.1f", k/1024}') MiB |"
  echo "| total RSS (all processes, shared pages double-counted) | $(awk -v k="$TOT_RSS" 'BEGIN{printf "%.1f", k/1024}') MiB |"
  echo "| peak total PSS (startup, settled, end) | $(awk -v k="$PEAK_PSS_KB" 'BEGIN{printf "%.1f", k/1024}') MiB |"
  echo "| total threads | $TOT_TH |"
  echo "| container CPU seconds while idle | ${CGROUP_CPU_S} s |"
  echo "| container CPU while idle | ${CGROUP_PCT}% of one core ($(awk -v p="$CGROUP_PCT" -v n="$CORES" 'BEGIN{printf "%.2f", p/n}')% of $CORES cores) |"
  if grep -q "Wolf API client connecting" "$RAW/app.log" 2>/dev/null; then
    echo "| live Wolf API data | yes (\`Wolf API client connecting\` in app log) |"
  else
    echo "| live Wolf API data | no matching log line |"
  fi
  echo
  echo "### Per-process breakdown (end of window)"
  echo
  echo "| process | pid | PSS MiB | RSS MiB | threads | CPU % of one core (window) |"
  echo "| --- | --- | ---: | ---: | ---: | ---: |"
  awk -F'\t' 'NF==6 { printf "| %s | %s | %s | %s | %s | %s |\n", $1, $2, $3, $4, $5, $6 }' "$RAW/aggregate.txt"
  echo
  echo "### Exact commands"
  echo
  echo '```sh'
  echo "docker build -t $IMAGE <see docs/measurements.md>"
  echo "crates/wolf-ui-rune/scripts/measure.sh $IMAGE $LABEL"
  echo '```'
  echo
  echo "Artifacts: \`$FRAME_PNG\`, \`$FRAMES/settled.png\`, raw samples in \`$RAW/\`."
} > "$MD"

cat "$MD"
log "wrote $MD"
