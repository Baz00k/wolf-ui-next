#!/usr/bin/env python3
"""Wolf's real virtual compositor as a measurement sidecar (issue #45 spike).

Runs the *same* GStreamer element Wolf uses to give Moonlight sessions their
desktop -- `waylanddisplaysrc` from gst-plugin-wayland-display -- instead of a
stand-in compositor. Everything below the element (socket naming, output size,
render target) is exactly what Wolf does in `start_video_producer`
(src/moonlight-server/streaming/streaming.cpp upstream):

    waylanddisplaysrc render_node=<node> !
      video/x-raw,width=W,height=H,framerate=FPS/1 !
      interpipesink sync=true async=false max-buffers=1

The sink is an appsink instead of `interpipesink`, so this sidecar can count
every composited frame, time the first one, and keep a few raw RGBx copies as
proof. It is not in the measured container: the app container only gets the
Wayland socket, like a Wolf app container.

Written for `scripts/measure-wolf.sh`. Environment:

  XDG_RUNTIME_DIR       required, the directory the Wayland socket is created in
  MEASURE_OUT           proof dir inside the container (default /frames)
  MEASURE_WIDTH         output width  (default 1920)
  MEASURE_HEIGHT        output height (default 1080)
  MEASURE_FPS           output refresh (default 60)
  MEASURE_RENDER_NODE   `software` or a DRM render node (default software)
  MEASURE_CAPTURE_EVERY seconds between raw frame captures (default 5, 0 = only
                        the first frame)
  MEASURE_CAPTURE_MAX   max raw frames kept (default 20)

Outputs in MEASURE_OUT:
  socket                the Wayland socket name, once the element created it
  stats.json            cumulative frames, fps, first frame/content timestamps
                        (rewritten every second, atomic)
  frames.json           metadata for each captured raw frame
  frame-*.raw           raw RGBx frames, converted to PNG by the host script
  final.json            one last snapshot when the sidecar is stopped

This file is executed with `python3 -` semantics inside the sidecar image
(measure-wolf-compositor.Dockerfile adds python3-gi); it is not meant to run on
the host.
"""

import json
import os
import signal
import sys
import time

import gi

gi.require_version("Gst", "1.0")
from gi.repository import GLib, Gst  # noqa: E402

WIDTH = int(os.environ.get("MEASURE_WIDTH", "1920"))
HEIGHT = int(os.environ.get("MEASURE_HEIGHT", "1080"))
FPS = int(os.environ.get("MEASURE_FPS", "60"))
RENDER_NODE = os.environ.get("MEASURE_RENDER_NODE", "software")
OUT = os.environ.get("MEASURE_OUT", "/frames")
CAPTURE_EVERY = float(os.environ.get("MEASURE_CAPTURE_EVERY", "5"))
CAPTURE_MAX = int(os.environ.get("MEASURE_CAPTURE_MAX", "20"))

# "Visible content" detector: sample every 16th byte of each R/G/B plane (the
# 4th byte of RGBx is padding and can hold garbage), and count bytes brighter
# than 5% grey. 1920x1080 -> ~121k samples; the old Rune scaffold, which was
# little more than a line of placeholder text, lights up ~0.034% of its pixels,
# i.e. ~40 samples here. A fully black output is exactly 0.
SAMPLE_STRIDE = 16
LIT_THRESHOLD = 13  # 5% of 255
LIT_FRACTION = 0.0001  # 0.01% of sampled channels
_LIT_TABLE = bytes(1 if i > LIT_THRESHOLD else 0 for i in range(256))

os.makedirs(OUT, exist_ok=True)

state = {
    "start_wall_ns": time.time_ns(),
    "t0_mono": time.monotonic(),
    "frames": 0,
    "first_frame_wall_ns": None,
    "first_frame_elapsed_s": None,
    "first_content_wall_ns": None,
    "first_content_elapsed_s": None,
    # The app container is launched after the compositor has warmed up; the
    # host writes its epoch-ns start into $OUT/app-start. Everything below is
    # relative to that, so startup garbage in the software output buffer cannot
    # masquerade as the app's first content frame.
    "app_start_wall_ns": None,
    "first_frame_after_start_wall_ns": None,
    "first_frame_after_start_elapsed_s": None,
    "first_content_after_start_wall_ns": None,
    "first_content_after_start_elapsed_s": None,
    "last_lit_fraction": 0.0,
    "max_lit_fraction": 0.0,
    "max_lit_fraction_after_start": 0.0,
    "width": WIDTH,
    "height": HEIGHT,
    "fps": FPS,
    "render_node": RENDER_NODE,
    "socket": None,
}
captures = []
# Every change of the lit fraction after the app started (and the frame it happened on), so a
# blank window flash can be told apart from the first frame with real UI.
TIMELINE_MAX = 40
TIMELINE_STEP = 0.002
TIMELINE_KEEP = 4  # raw frames kept for the first changes (8 MB each, /tmp is RAM)
last_capture_mono = None
capture_format = "RGBx"

pipeline = None
appsink = None
loop = GLib.MainLoop()
bus = None


def write_json(name, obj):
    path = os.path.join(OUT, name)
    tmp = path + ".tmp"
    with open(tmp, "w") as f:
        json.dump(obj, f, indent=2, sort_keys=True)
        f.write("\n")
    os.replace(tmp, path)


def rounded_stats():
    elapsed = time.monotonic() - state["t0_mono"]
    return {
        **state,
        "elapsed_s": round(elapsed, 3),
        "fps_measured": round(state["frames"] / elapsed, 3) if elapsed > 0 else 0.0,
        "wall_ns": time.time_ns(),
    }


def stats_tick():
    write_json("stats.json", rounded_stats())
    return True


def sample_lit_fraction(data):
    """Fraction of sampled R/G/B bytes above 5% grey. Pure C-level bytes ops."""
    tables = _LIT_TABLE
    total = 0
    lit = 0
    for offset in (0, 1, 2):
        chunk = bytes(data[offset::SAMPLE_STRIDE])
        total += len(chunk)
        lit += sum(chunk.translate(tables))
    return lit / total if total else 0.0


def capture(data, lit_fraction):
    global captures, last_capture_mono
    now = time.monotonic()
    elapsed_ms = int((now - state["t0_mono"]) * 1000)
    name = f"frame-{state['frames']:06d}-t{elapsed_ms:06d}.raw"
    with open(os.path.join(OUT, name), "wb") as f:
        f.write(data)
    meta = {
        "file": name,
        "frame_number": state["frames"],
        "elapsed_ms": elapsed_ms,
        "wall_ns": time.time_ns(),
        "width": WIDTH,
        "height": HEIGHT,
        "format": capture_format,
        "lit_fraction": round(lit_fraction, 6),
    }
    captures.append(meta)
    write_json("frames.json", {"frames": captures})
    print(
        f"CAPTURE {name} elapsed_ms={elapsed_ms} lit_fraction={lit_fraction:.6f}",
        flush=True,
    )
    last_capture_mono = now


def read_app_start():
    """The host writes the app container's start time just before `docker run`."""
    if state["app_start_wall_ns"] is not None:
        return True
    try:
        with open(os.path.join(OUT, "app-start")) as f:
            value = int(f.read().strip())
    except (OSError, ValueError):
        return False
    if value <= 0:
        return False
    state["app_start_wall_ns"] = value
    print(f"APP_START wall_ns={value}", flush=True)
    return True


def on_new_sample(sink):
    global capture_format
    sample = sink.emit("pull-sample")
    if sample is None:
        return Gst.FlowReturn.OK
    buf = sample.get_buffer()
    caps = sample.get_caps()
    if caps is not None and caps.get_size() > 0:
        capture_format = caps.get_structure(0).get_value("format") or capture_format

    state["frames"] += 1
    now_wall = time.time_ns()
    if state["first_frame_wall_ns"] is None:
        state["first_frame_wall_ns"] = now_wall
        state["first_frame_elapsed_s"] = round(time.monotonic() - state["t0_mono"], 3)
        print(f"FIRST_FRAME wall_ns={now_wall}", flush=True)

    started = read_app_start()
    if started:
        # First frame the compositor produced once the app was launched.
        if state["first_frame_after_start_wall_ns"] is None:
            state["first_frame_after_start_wall_ns"] = now_wall
            state["first_frame_after_start_elapsed_s"] = round(
                time.monotonic() - state["t0_mono"], 3
            )
            print(f"FIRST_FRAME_AFTER_START wall_ns={now_wall}", flush=True)

    ok, info = buf.map(Gst.MapFlags.READ)
    if not ok:
        return Gst.FlowReturn.OK
    try:
        keep_frame = False
        lit = sample_lit_fraction(info.data)
        state["last_lit_fraction"] = round(lit, 6)
        if lit > state["max_lit_fraction"]:
            state["max_lit_fraction"] = round(lit, 6)
        if started:
            timeline = state.setdefault("lit_timeline_after_start", [])
            if len(timeline) < TIMELINE_MAX and (
                not timeline or abs(lit - timeline[-1]["lit"]) > TIMELINE_STEP
            ):
                timeline.append({"wall_ns": now_wall, "lit": round(lit, 6), "frame": state["frames"]})
                if lit > 0 and len(timeline) <= TIMELINE_KEEP:
                    keep_frame = True  # proof frame for each early change
            if lit > state["max_lit_fraction_after_start"]:
                state["max_lit_fraction_after_start"] = round(lit, 6)
            if (
                state["first_content_after_start_wall_ns"] is None
                and lit > LIT_FRACTION
            ):
                state["first_content_after_start_wall_ns"] = now_wall
                state["first_content_after_start_elapsed_s"] = round(
                    time.monotonic() - state["t0_mono"], 3
                )
                state["first_content_wall_ns"] = now_wall
                state["first_content_elapsed_s"] = state[
                    "first_content_after_start_elapsed_s"
                ]
                print(f"FIRST_CONTENT_AFTER_START wall_ns={now_wall}", flush=True)
                keep_frame = True

        now = time.monotonic()
        due = last_capture_mono is None or (
            CAPTURE_EVERY > 0 and now - last_capture_mono >= CAPTURE_EVERY
        )
        # Always keep the first visible-content frame (proof of what "first content" was).
        if keep_frame or (due and len(captures) < CAPTURE_MAX):
            capture(bytes(info.data), lit)
    finally:
        buf.unmap(info)
    return Gst.FlowReturn.OK


def find_socket():
    """Wayland's ListeningSocketSource::new_auto() picks the first free
    wayland-N in XDG_RUNTIME_DIR; the element does not expose the name as a
    property. Diff the directory before/after start to find ours."""
    try:
        names = [
            n
            for n in os.listdir(os.environ["XDG_RUNTIME_DIR"])
            if n.startswith("wayland-") and not n.endswith(".lock")
        ]
    except OSError:
        names = []
    for name in sorted(names):
        if name not in existing_sockets:
            state["socket"] = name
            write_json("socket", {"wayland_display": name})
            print(f"SOCKET {name}", flush=True)
            return False
    return True


def on_bus_message(_bus, message):
    if message.type == Gst.MessageType.ERROR:
        err, debug = message.parse_error()
        print(f"PIPELINE_ERROR {err} {debug}", file=sys.stderr, flush=True)
        loop.quit()
    elif message.type == Gst.MessageType.EOS:
        print("PIPELINE_EOS", flush=True)
        loop.quit()
    return True


def shutdown(_signum=None, _frame=None):
    write_json("stats.json", rounded_stats())
    write_json("final.json", rounded_stats())
    print(f"FINAL {json.dumps(rounded_stats(), sort_keys=True)}", flush=True)
    if pipeline is not None:
        pipeline.set_state(Gst.State.NULL)
    loop.quit()
    return False


def main():
    global pipeline, appsink, bus, existing_sockets
    Gst.init(None)

    existing_sockets = set()
    try:
        existing_sockets = {
            n
            for n in os.listdir(os.environ["XDG_RUNTIME_DIR"])
            if n.startswith("wayland-") and not n.endswith(".lock")
        }
    except OSError:
        pass

    desc = (
        f"waylanddisplaysrc name=wolf_wayland_source render-node={RENDER_NODE} ! "
        f"video/x-raw,width={WIDTH},height={HEIGHT},framerate={FPS}/1 ! "
        "queue max-size-buffers=2 leaky=downstream ! "
        "appsink name=sink emit-signals=true sync=true max-buffers=1 drop=false "
        "wait-on-eos=false"
    )
    print(f"PIPELINE {desc}", flush=True)
    pipeline = Gst.parse_launch(desc)
    appsink = pipeline.get_by_name("sink")
    appsink.connect("new-sample", on_new_sample)

    bus = pipeline.get_bus()
    bus.add_signal_watch()
    bus.connect("message", on_bus_message)

    GLib.unix_signal_add(GLib.PRIORITY_HIGH, signal.SIGTERM, shutdown)
    GLib.unix_signal_add(GLib.PRIORITY_HIGH, signal.SIGINT, shutdown)
    GLib.timeout_add(1000, stats_tick)
    GLib.timeout_add(100, find_socket)

    ret = pipeline.set_state(Gst.State.PLAYING)
    if ret == Gst.StateChangeReturn.FAILURE:
        print("PIPELINE_FAILED_TO_PLAY", file=sys.stderr, flush=True)
        return 1

    write_json("stats.json", rounded_stats())
    loop.run()
    return 0


if __name__ == "__main__":
    sys.exit(main())
