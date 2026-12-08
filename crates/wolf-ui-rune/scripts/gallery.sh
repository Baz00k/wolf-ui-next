#!/usr/bin/env bash
# Reference gallery: photograph the Dioxus app and the Rune app in Wolf's real
# compositor, on the same live dev Wolf data, screen state by screen state.
#
#   scripts/gallery.sh --app both            # default: rebuild both, capture both
#   scripts/gallery.sh --app rune            # rerun after Rune polish changes
#   scripts/gallery.sh --app rune --no-build # reuse wolf-ui-gallery-rune:dev
#   scripts/gallery.sh --app both --only 03,04,05
#
# Output (default /tmp/wolf-rune-proof/reference):
#   dioxus/<NN>-<state>.png         full 1920x1080 frames from Wolf's compositor
#   rune/<NN>-<state>.png
#   side-by-side/<NN>-<state>.png   Dioxus left, Rune right
#   CAPTURE.md                      what was captured, when, and how lit each frame is
#
# How it works: a sidecar runs Wolf's own `waylanddisplaysrc` (same element and
# caps as measure-wolf.sh) and writes the next composited frame whenever the host
# drops a `request` file in its output directory. Each app gets a plan file:
#   <name>|<settle_ms>|<tokens>
# A dev-only hook inside the app (see src/gallery.rs in each crate, committed as
# `gallery-only: ...`) replays the tokens through the app's own input path, waits
# `settle_ms`, then writes `ready-<name>` and blocks on `go-<name>`. The host
# grabs two frames 0.4 s apart and keeps the settled one, so animations never end
# up in the reference. The app and the compositor only ever see the live dev Wolf
# API socket, exactly like a Moonlight session.
#
# Env: OUT (default /tmp/wolf-rune-proof/reference), WOLF_CONTAINER
# (default wolf-ui-next-dev-wolf-1), COMPOSITOR_IMAGE, WIDTH/HEIGHT/FPS.
set -euo pipefail

APP=both
BUILD=1
ONLY=""
OUT=${OUT:-/tmp/wolf-rune-proof/reference}
WOLF_CT=${WOLF_CONTAINER:-wolf-ui-next-dev-wolf-1}
COMP_IMAGE=${COMPOSITOR_IMAGE:-wolf-ui-measure-wolf-compositor:dev}
# The dev Wolf API socket is shared; each pass gets a PRIVATE XDG_RUNTIME_DIR so
# concurrent measurement agents (which delete their own wayland-N socket at the
# end) can never remove ours.
WOLF_SOCKET_DIR=${WOLF_SOCKET_DIR:-/tmp/sockets}
RUN_XDG=""
WIDTH=${WIDTH:-1920}
HEIGHT=${HEIGHT:-1080}
FPS=${FPS:-60}
RENDER_NODE=${RENDER_NODE:-software}
SETTLE_GRAB=${SETTLE_GRAB:-0.4}
GRAB_TRIES=${GRAB_TRIES:-6}

SCRIPT_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
REPO=$(cd "$SCRIPT_DIR/../../.." && pwd)
COMP_SCRIPT="$SCRIPT_DIR/gallery-compositor.py"

while [ $# -gt 0 ]; do
  case "$1" in
    --app) APP=${2:?--app needs dioxus|rune|both}; shift 2 ;;
    --app=*) APP=${1#--app=}; shift ;;
    --only) ONLY=${2:?--only needs a prefix list}; shift 2 ;;
    --only=*) ONLY=${1#--only=}; shift ;;
    --no-build) BUILD=0; shift ;;
    -h|--help) sed -n '2,40p' "$0"; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done

case "$APP" in
  dioxus|rune|both) ;;
  *) echo "--app must be dioxus, rune or both" >&2; exit 2 ;;
esac

mkdir -p "$OUT/dioxus" "$OUT/rune" "$OUT/side-by-side"

log() { printf '== %s\n' "$*" >&2; }
have() { docker image inspect "$1" >/dev/null 2>&1; }

# ---------- preconditions -------------------------------------------------

docker inspect "$WOLF_CT" >/dev/null 2>&1 || {
  echo "dev Wolf container not found: $WOLF_CT (mise run wolf-up)" >&2
  exit 1
}
[ -S "$WOLF_SOCKET_DIR/wolf.sock" ] || log "WARNING: $WOLF_SOCKET_DIR/wolf.sock is missing; the apps will render their error state"
[ -f "$COMP_SCRIPT" ] || { echo "missing $COMP_SCRIPT" >&2; exit 1; }
WOLF_IMAGE=$(docker inspect -f '{{.Config.Image}}' "$WOLF_CT")

if ! have "$COMP_IMAGE"; then
  log "building Wolf compositor sidecar $COMP_IMAGE from $WOLF_IMAGE"
  docker build --progress=plain \
    --build-arg "WOLF_IMAGE=$WOLF_IMAGE" \
    -f "$SCRIPT_DIR/measure-wolf-compositor.Dockerfile" \
    -t "$COMP_IMAGE" "$REPO" > "$OUT/compositor-build.log" 2>&1 || {
      tail -40 "$OUT/compositor-build.log" >&2
      exit 1
    }
fi
if ! docker run --rm --entrypoint gst-inspect-1.0 "$COMP_IMAGE" waylanddisplaysrc >/dev/null 2>&1; then
  echo "sidecar image $COMP_IMAGE has no waylanddisplaysrc; rebuild it" >&2
  exit 1
fi

if [ "$BUILD" = 1 ]; then
  case "$APP" in
    dioxus|both)
      log "building wolf-ui-gallery-dioxus:dev"
      docker build --progress=plain -t wolf-ui-gallery-dioxus:dev "$REPO" \
        > "$OUT/dioxus-build.log" 2>&1 || { tail -60 "$OUT/dioxus-build.log" >&2; exit 1; }
      ;;
  esac
  case "$APP" in
    rune|both)
      log "building wolf-ui-gallery-rune:dev"
      docker build --progress=plain -f "$REPO/crates/wolf-ui-rune/Dockerfile" \
        -t wolf-ui-gallery-rune:dev "$REPO" \
        > "$OUT/rune-build.log" 2>&1 || { tail -60 "$OUT/rune-build.log" >&2; exit 1; }
      ;;
  esac
fi

# ---------- plans ---------------------------------------------------------
#
# Tokens are replayed 300 ms apart (`WOLF_UI_GALLERY_GAP_MS` in the hook);
# `sleep:<ms>` waits instead. `Gamepad`/`Keyboard` switch the footer's input mode
# through the app's own input system (Dioxus: InputEvent::SourceChanged; Rune:
# input mode).
#
# One pass = one app process. Each pass walks to its states from a fresh launch, so a modal
# close (or a Rune focus quirk after one) can never poison the next screenshot. `--only`
# filters states, not passes: a pass with no selected state is skipped and later passes still
# get a clean process.
#
# Profile grid: Alice, Bob (PIN 1234), Empty, Stress. Alice has 3 apps (Test ball ready,
# Steam and Broken Pull need their image); Stress has 20 "Arcade NN" apps plus "宇宙 Adventure",
# the only profile whose library needs scrolling. Alice's Available order is Test ball, Steam,
# Broken Pull; A-Z moves Broken Pull first.

DIOXUS_APPS='sleep:6000 Enter sleep:4500'
RUNE_APPS='sleep:6000 Down Left Left Left Enter sleep:4500'

plan_for() {
  # Parity mode (default): Rune replays the Dioxus key sequence, so any frame that differs
  # because focus landed elsewhere is an input-parity bug, not a script quirk.
  # GALLERY_RUNE_PLANS=1 restores the Rune-specific walks below.
  local app=$1 pass=$2
  [ "$app" = rune ] && [ "${GALLERY_RUNE_PLANS:-0}" != 1 ] && app=dioxus
  case "$pass:$app" in
    main:dioxus)
      cat <<'EOF'
01-profiles-focused|1500|sleep:6000
02-profiles-pin-focused|1200|Right
03a-profile-pin-empty|1600|Enter
03b-profile-pin-2digits|1600|Enter Right Enter
04-apps-alice-first|4500|Escape Left Enter
05-apps-not-installed|2000|Right
06-apps-sort-az|2500|F Right Enter
07-apps-last-row-stress|4500|Escape Right Right Right Enter Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down
EOF
      ;;
    main:rune)
      cat <<'EOF'
01-profiles-focused|1500|sleep:6000 Down Left Left Left
02-profiles-pin-focused|1200|Right
03a-profile-pin-empty|1600|Enter
03b-profile-pin-2digits|1600|digit:1 digit:2
04-apps-alice-first|4500|Escape Left Enter
05-apps-not-installed|2000|Right Right
06-apps-sort-az|2500|F Right Enter
07-apps-last-row-stress|4500|Escape sleep:1500 Down sleep:600 Enter sleep:600 Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down
EOF
      ;;
    dialogs-a:dioxus)
      cat <<EOF
08-app-actions-installed|1500|$DIOXUS_APPS Enter
EOF
      ;;
    dialogs-a:rune)
      cat <<EOF
08-app-actions-installed|1500|$RUNE_APPS Right Enter
EOF
      ;;
    dialogs-b:dioxus)
      cat <<EOF
09-app-actions-not-installed|1500|$DIOXUS_APPS Right Enter
EOF
      ;;
    dialogs-b:rune)
      cat <<EOF
09-app-actions-not-installed|1500|$RUNE_APPS Right Right Enter
EOF
      ;;
    lobby:dioxus)
      cat <<'EOF'
10-lobby-actions|2000|sleep:6000 Down Enter
EOF
      ;;
    lobby:rune)
      cat <<'EOF'
10-lobby-actions|2000|sleep:6000 Down Down Enter
EOF
      ;;
    session:dioxus)
      cat <<'EOF'
11-session-confirm|1500|sleep:6000 Up Enter
EOF
      ;;
    session:rune)
      cat <<'EOF'
11-session-confirm|1500|sleep:6000 Enter
EOF
      ;;
    footer:dioxus)
      cat <<'EOF'
14a-footer-keyboard|1500|sleep:6000
14b-footer-gamepad|1500|Gamepad
EOF
      ;;
    footer:rune)
      cat <<'EOF'
14a-footer-keyboard|1500|sleep:6000 Down Left Left Left
14b-footer-gamepad|1500|Gamepad
EOF
      ;;
    settings:dioxus)
      cat <<'EOF'
12-settings|4000|sleep:6000 Up Enter
13-image-updates|1500|
EOF
      ;;
    settings:rune)
      cat <<'EOF'
12-settings|4000|sleep:6000 Enter Escape
13-image-updates|2500|Enter
EOF
      ;;
  esac
}

PASSES="main dialogs-a dialogs-b lobby session footer settings"

pass_has_selected() {
  local app=$1 pass=$2 name
  while IFS='|' read -r name _ _; do
    name=$(printf '%s' "$name" | tr -d '[:space:]')
    [ -n "$name" ] || continue
    selected "$name" && return 0
  done < <(plan_for "$app" "$pass")
  return 1
}

image_for() {
  case "$1" in
    dioxus) echo wolf-ui-gallery-dioxus:dev ;;
    rune) echo wolf-ui-gallery-rune:dev ;;
  esac
}

selected() {
  [ -z "$ONLY" ] && return 0
  local name=$1 prefix
  IFS=',' read -ra prefixes <<<"$ONLY"
  for prefix in "${prefixes[@]}"; do
    case "$name" in "$prefix"*) return 0 ;; esac
  done
  return 1
}

# ---------- compositor + app lifecycle ------------------------------------

RUN=""
COMP_CT=""
APP_CT=""
SOCKET=""

remove_socket() {
  local s=$1
  [ -n "$s" ] || return 0
  docker run --rm -v "$RUN_XDG:$RUN_XDG" --entrypoint rm "$COMP_IMAGE" \
    -f "$RUN_XDG/$s" "$RUN_XDG/$s.lock" >/dev/null 2>&1 || true
}

# GTK/WebKit create root-owned files (dconf) in the XDG dir; clear the leftovers
# from inside a container, then the empty dir from the host.
remove_runtime_dir() {
  local dir=$1
  [ -n "$dir" ] || return 0
  rm -rf "$dir" 2>/dev/null || true
  if [ -d "$dir" ]; then
    docker run --rm -v "$dir:$dir" --entrypoint sh "$COMP_IMAGE" -c "rm -rf '$dir'/* '$dir'/.[!.]*" >/dev/null 2>&1 || true
  fi
  rm -rf "$dir" 2>/dev/null || true
}

cleanup() {
  docker rm -f "$APP_CT" "$COMP_CT" >/dev/null 2>&1 || true
  remove_socket "$SOCKET"
  remove_runtime_dir "$RUN_XDG"
  stop_gallery_lobby
}

trap cleanup EXIT

start_compositor() {
  RUN="$OUT/.run-$1-$$-$RANDOM"
  mkdir -p "$RUN/frames" "$RUN/app"
  RUN_XDG=$(mktemp -d /tmp/wolf-gallery-xdg.XXXXXX)
  chmod 777 "$RUN_XDG"
  COMP_CT="wolf-gallery-comp-$$-$RANDOM"
  APP_CT="wolf-gallery-app-$$-$RANDOM"
  SOCKET=""

  log "starting Wolf compositor (${WIDTH}x${HEIGHT}@${FPS}, render-node=$RENDER_NODE)"
  docker run -d --name "$COMP_CT" \
    --entrypoint python3 \
    -e XDG_RUNTIME_DIR="$RUN_XDG" \
    -e OUT=/frames \
    -e WIDTH="$WIDTH" \
    -e HEIGHT="$HEIGHT" \
    -e FPS="$FPS" \
    -e RENDER_NODE="$RENDER_NODE" \
    -v "$RUN_XDG:$RUN_XDG" \
    -v "$RUN/frames:/frames" \
    -v "$COMP_SCRIPT:/gallery-compositor.py:ro" \
    "$COMP_IMAGE" /gallery-compositor.py >/dev/null

  local attempts=300
  for _ in $(seq 1 "$attempts"); do
    if [ -s "$RUN/frames/socket" ]; then
      SOCKET=$(sed -n 's/.*"wayland_display": "\([^"]*\)".*/\1/p' "$RUN/frames/socket")
      [ -n "$SOCKET" ] && break
    fi
    if [ "$(docker inspect -f '{{.State.Running}}' "$COMP_CT" 2>/dev/null)" != "true" ]; then
      break
    fi
    sleep 0.1
  done
  if [ -z "$SOCKET" ]; then
    docker logs "$COMP_CT" >&2 || true
    echo "compositor did not create a Wayland socket" >&2
    exit 1
  fi
  log "compositor ready: WAYLAND_DISPLAY=$SOCKET"
}

start_app() {
  local image=$1 settings=$2
  log "launching $image (settings=$settings)"
  docker run -d --name "$APP_CT" \
    -e UNAME=root \
    -e PUID=0 \
    -e PGID=0 \
    -e XDG_RUNTIME_DIR="$RUN_XDG" \
    -e WAYLAND_DISPLAY="$SOCKET" \
    -e WOLF_SOCKET_PATH="$WOLF_SOCKET_DIR/wolf.sock" \
    -e WOLF_UI_SETTINGS_ENABLED="$settings" \
    -e WOLF_UI_AUTOUPDATE=false \
    -e GAMESCOPE_WIDTH="$WIDTH" \
    -e GAMESCOPE_HEIGHT="$HEIGHT" \
    -e RUST_LOG="${RUST_LOG:-wolf_ui=info,wolf_ui_rune=info,wolf_api=info}" \
    -e WOLF_UI_GALLERY_PLAN=/coord/plan.txt \
    -e WOLF_UI_GALLERY_DIR=/coord \
    -v "$RUN_XDG:$RUN_XDG" \
    -v "$WOLF_SOCKET_DIR:$WOLF_SOCKET_DIR" \
    -v "$RUN/app:/coord" \
    "$image" >/dev/null
}

# ---------- frame grabs ----------------------------------------------------

grab_once() {
  local id=$1
  printf '%s\n' "$id" > "$RUN/frames/request.tmp"
  mv "$RUN/frames/request.tmp" "$RUN/frames/request"
  for _ in $(seq 1 400); do
    [ -s "$RUN/frames/shot-$id.done" ] && break
    sleep 0.05
  done
  if [ ! -s "$RUN/frames/shot-$id.done" ]; then
    echo "grab $id: compositor did not answer" >&2
    return 1
  fi
  convert -size "${WIDTH}x${HEIGHT}" -depth 8 "rgba:$RUN/frames/shot-$id.raw" -alpha off "$RUN/$id.png"
  rm -f "$RUN/frames/shot-$id.raw" "$RUN/frames/shot-$id.done"
}

# Photograph the settled frame: two grabs a moment apart must be pixel-identical
# (no spinner, caret, hover or transition caught mid-flight).
grab_stable() {
  local name=$1 out=$2 prev="" cur attempt diff
  for attempt in $(seq 1 "$GRAB_TRIES"); do
    cur="$RUN/$name-$attempt.png"
    grab_once "$name-$attempt" || return 1
    if [ -n "$prev" ]; then
      diff=$(compare -metric AE "$prev" "$cur" null: 2>&1 || true)
      diff=${diff%%.*}
      if [ "${diff:-1}" = "0" ]; then
        mv "$cur" "$out"
        rm -f "$prev"
        return 0
      fi
      rm -f "$prev"
    fi
    prev=$cur
    sleep "$SETTLE_GRAB"
  done
  # Never settled: keep the last frame and say so loudly.
  mv "$prev" "$out" 2>/dev/null || true
  log "WARNING: $name never settled; using the last frame"
}

# Wait for the app hook to announce that `name` has settled (it then blocks on
# go-<name>). Times out after ~2 min, or when the app container dies.
wait_ready() {
  local app=$1 mode=$2 name=$3 ready="$RUN/app/ready-$3" waited=0
  log "[$app/$mode] waiting for $name"
  while [ ! -e "$ready" ]; do
    sleep 0.1
    waited=$((waited + 1))
    if [ "$waited" -gt 1200 ]; then
      log "[$app/$mode] TIMEOUT waiting for $name"
      return 1
    fi
    if [ "$(docker inspect -f '{{.State.Running}}' "$APP_CT" 2>/dev/null)" != "true" ]; then
      log "[$app/$mode] app container exited while waiting for $name"
      return 1
    fi
  done
  return 0
}

capture_pass() {
  local app=$1 mode=$2 settings=$3 image name settle tokens
  image=$(image_for "$app")

  start_compositor "$app-$mode"
  printf '%s' "$(plan_for "$app" "$mode")" > "$RUN/app/plan.txt"

  start_app "$image" "$settings"
  sleep 5

  local manifest="$OUT/capture-$app.txt"
  while IFS='|' read -r name settle tokens; do
    name=$(printf '%s' "$name" | tr -d '[:space:]')
    [ -n "$name" ] || continue
    wait_ready "$app" "$mode" "$name" || { echo "$name|MISSING|" >> "$manifest"; : > "$RUN/app/go-$name"; continue; }
    if ! selected "$name"; then
      : > "$RUN/app/go-$name"
      continue
    fi

    grab_stable "$name" "$OUT/$app/$name.png" || true
    local lit=""
    if [ -f "$OUT/$app/$name.png" ]; then
      lit=$(convert "$OUT/$app/$name.png" -colorspace Gray -format '%[fx:mean]' info:)
    fi
    echo "$name|$OUT/$app/$name.png|$lit" >> "$manifest"
    log "[$app/$mode] captured $name (lit=$lit)"

    : > "$RUN/app/go-$name"
  done < <(plan_for "$app" "$mode")

  docker logs "$APP_CT" > "$OUT/logs-$app-$mode-app.txt" 2>&1 || true
  docker logs "$COMP_CT" > "$OUT/logs-$app-$mode-compositor.txt" 2>&1 || true
  docker stop -t 3 "$APP_CT" >/dev/null 2>&1 || true
  docker stop -t 3 "$COMP_CT" >/dev/null 2>&1 || true
  docker rm -f "$APP_CT" "$COMP_CT" >/dev/null 2>&1 || true
  remove_socket "$SOCKET"
  APP_CT=""
  COMP_CT=""
  SOCKET=""
  rm -rf "$RUN"
  remove_runtime_dir "$RUN_XDG"
  RUN_XDG=""
  log "[$app/$mode] done"
}

# ---------- dev Wolf API (lobby setup/teardown) -----------------------------
#
# State 10 needs a multi-user lobby. The app's own co-op flow drops the first press
# after the Protect-lobby step changes focus in this build, so the gallery creates
# the lobby through the same dev Wolf API the app uses and stops it afterwards. The
# apps then see it exactly like a lobby another player created.
WOLF_SOCK="$WOLF_SOCKET_DIR/wolf.sock"
LOBBY_ID=""

wolf_get() {
  curl -s --unix-socket "$WOLF_SOCK" "http://localhost$1"
}

wolf_post() {
  curl -s --unix-socket "$WOLF_SOCK" -X POST -H 'Content-Type: application/json' \
    --data "$2" "http://localhost$1"
}

create_gallery_lobby() {
  local body
  body=$(python3 - "$WOLF_SOCK" <<'PY'
import json, subprocess, sys
sock = sys.argv[1]

def call(args):
    return subprocess.run(["curl", "-s", "--unix-socket", sock] + args,
                          capture_output=True, text=True).stdout

profiles = json.loads(call(["http://localhost/api/v1/profiles"]))
app = None
for profile in profiles.get("profiles", []):
    if profile.get("id") != "alice":
        continue
    for candidate in profile.get("apps", []):
        if candidate.get("title") == "Test ball":
            app = candidate
if app is None:
    sys.exit(0)
request = {
    "audio_settings": {"channel_count": 2},
    "client_settings": None,
    "icon_png_path": app.get("icon_png_path"),
    "multi_user": True,
    "name": "Alice's lobby",
    "pin": None,
    "profile_id": "alice",
    "runner": app["runner"],
    "runner_state_folder": "profile-data/alice/378473508",
    "stop_when_everyone_leaves": False,
    "video_settings": {
        "width": 1920,
        "height": 1080,
        "refresh_rate": 60,
        "runner_render_node": app.get("render_node") or "",
        "wayland_render_node": app.get("render_node") or "",
        "video_producer_buffer_caps": "",
    },
}
print(json.dumps(request))
PY
)
  [ -n "$body" ] || return 1
  # Wolf may answer "Lobby setup timed out" while still creating the lobby.
  wolf_post "/api/v1/lobbies/create" "$body" >/dev/null 2>&1 || true
  local waited=0 lobbies
  while [ "$waited" -lt 100 ]; do
    lobbies=$(wolf_get "/api/v1/lobbies")
    LOBBY_ID=$(printf '%s' "$lobbies" | python3 -c '
import json, sys
try:
    data = json.load(sys.stdin)
except Exception:
    sys.exit(0)
for lobby in data.get("lobbies", []):
    if lobby.get("multi_user"):
        print(lobby.get("id", ""))
        break
')
    [ -n "$LOBBY_ID" ] && break
    sleep 0.1
    waited=$((waited + 1))
  done
  [ -n "$LOBBY_ID" ]
}

stop_gallery_lobby() {
  [ -n "$LOBBY_ID" ] || return 0
  wolf_post "/api/v1/lobbies/stop" "{\"lobby_id\":\"$LOBBY_ID\",\"pin\":null}" >/dev/null 2>&1 || true
  log "stopped gallery lobby $LOBBY_ID"
  LOBBY_ID=""
}

capture_app() {
  local app=$1 pass settings
  have "$(image_for "$app")" || { echo "missing image $(image_for "$app") (drop --no-build)" >&2; exit 1; }
  : > "$OUT/capture-$app.txt"

  for pass in $PASSES; do
    pass_has_selected "$app" "$pass" || continue
    # Settings screens need WOLF_UI_SETTINGS_ENABLED=true; production default is false, so
    # every other pass runs with the cog hidden and matches the real profile screens.
    settings=false
    [ "$pass" = settings ] && settings=true
    if [ "$pass" = lobby ]; then
      create_gallery_lobby || { log "[$app] could not create a lobby; skipping state 10"; continue; }
    fi
    capture_pass "$app" "$pass" "$settings"
    if [ "$pass" = lobby ]; then
      stop_gallery_lobby
    fi
  done
}

# ---------- side by side ---------------------------------------------------

side_by_side() {
  local name d r
  for d in "$OUT/dioxus"/*.png; do
    [ -e "$d" ] || continue
    name=$(basename "$d")
    r="$OUT/rune/$name"
    [ -f "$r" ] || continue
    convert "$d" "$r" +append "$OUT/side-by-side/$name"
  done
}

# ---------- go -------------------------------------------------------------

if [ "$APP" = dioxus ] || [ "$APP" = both ]; then
  capture_app dioxus
fi
if [ "$APP" = rune ] || [ "$APP" = both ]; then
  capture_app rune
fi
side_by_side

{
  echo "# Reference gallery capture"
  echo
  echo "Dev Wolf: \`$WOLF_CT\` (\`$WOLF_IMAGE\`), waylanddisplaysrc ${WIDTH}x${HEIGHT}@${FPS}, render-node=$RENDER_NODE."
  echo "Captured $(date -u +%Y-%m-%dT%H:%M:%SZ)."
  echo
  for app in dioxus rune; do
    [ -f "$OUT/capture-$app.txt" ] || continue
    echo "## $app"
    echo
    echo "| state | file | mean luminance |"
    echo "| --- | --- | ---: |"
    while IFS='|' read -r name path lit; do
      echo "| $name | \`${path:-missing}\` | ${lit:-–} |"
    done < <(sort "$OUT/capture-$app.txt")
    echo
  done
} > "$OUT/CAPTURE.md"

log "done. capture manifest: $OUT/CAPTURE.md"
