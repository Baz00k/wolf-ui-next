#!/usr/bin/env python3
"""Wolf's real virtual compositor with on-demand frame grabs (reference gallery).

Same GStreamer element/pipeline Wolf uses for every Moonlight session
(`waylanddisplaysrc` from gst-plugin-wayland-display), wrapped as an appsink so
`scripts/gallery.sh` can photograph the composited 1920x1080 output at exact
moments instead of on a timer.

Protocol (files in OUT, which the host mounts from a run directory):

    request               host writes `<id>` to ask for the next frame
    shot-<id>.raw         writte  the next composited frame (RGBx, WIDTH x HEIGHT x 4)
    shot-<id>.done        sentinel: shot-<id>.raw is complete
    socket                {"wayland_display": "wayland-N"} once the element listens

The host converts the raw frame to PNG and deletes request/shot files. Nothing
here measures or changes the compositor: caps, socket naming and the software
render target are exactly what `scripts/measure-wolf-compositor.py` uses.

Environment: XDG_RUNTIME_DIR (required), OUT (default /frames),
WIDTH/HEIGHT/FPS (default 1920x1080@60), RENDER_NODE (default software).
"""

import json
import os
import signal
import sys
import time

import gi

gi.require_version("Gst", "1.0")
from gi.repository import GLib, Gst  # noqa: E402

WIDTH = int(os.environ.get("WIDTH", "1920"))
HEIGHT = int(os.environ.get("HEIGHT", "1080"))
FPS = int(os.environ.get("FPS", "60"))
RENDER_NODE = os.environ.get("RENDER_NODE", "software")
OUT = os.environ.get("OUT", "/frames")

os.makedirs(OUT, exist_ok=True)

state = {"frames": 0, "socket": None}
existing_sockets = set()
pipeline = None
loop = GLib.MainLoop()


def write_json(name, obj):
    path = os.path.join(OUT, name)
    tmp = path + ".tmp"
    with open(tmp, "w") as f:
        json.dump(obj, f, sort_keys=True)
        f.write("\n")
    os.replace(tmp, path)


def find_socket():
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


def take_request():
    path = os.path.join(OUT, "request")
    try:
        with open(path) as f:
            request_id = f.read().strip()
    except OSError:
        return None
    if not request_id:
        return None
    try:
        os.unlink(path)
    except OSError:
        pass
    return request_id


def save_shot(request_id, data):
    raw = os.path.join(OUT, f"shot-{request_id}.raw")
    tmp = raw + ".tmp"
    with open(tmp, "wb") as f:
        f.write(data)
    os.replace(tmp, raw)
    with open(os.path.join(OUT, f"shot-{request_id}.done"), "w") as f:
        f.write(f"{state['frames']}\n")
    print(f"SHOT {request_id} frame={state['frames']}", flush=True)


def on_new_sample(sink):
    sample = sink.emit("pull-sample")
    if sample is None:
        return Gst.FlowReturn.OK
    buf = sample.get_buffer()
    state["frames"] += 1

    request_id = take_request()
    if request_id is not None:
        ok, info = buf.map(Gst.MapFlags.READ)
        if ok:
            try:
                save_shot(request_id, bytes(info.data))
            finally:
                buf.unmap(info)
    return Gst.FlowReturn.OK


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
    write_json("final.json", {"frames": state["frames"], "wall_ns": time.time_ns()})
    if pipeline is not None:
        pipeline.set_state(Gst.State.NULL)
    loop.quit()
    return False


def main():
    global pipeline, existing_sockets
    Gst.init(None)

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
    GLib.timeout_add(100, find_socket)

    ret = pipeline.set_state(Gst.State.PLAYING)
    if ret == Gst.StateChangeReturn.FAILURE:
        print("PIPELINE_FAILED_TO_PLAY", file=sys.stderr, flush=True)
        return 1

    write_json("stats.json", {"width": WIDTH, "height": HEIGHT, "fps": FPS})
    loop.run()
    return 0


if __name__ == "__main__":
    sys.exit(main())
