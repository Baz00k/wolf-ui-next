# Wolf's own virtual compositor as a measurement sidecar (issue #45 spike).
#
# This is the Wolf image itself -- `waylanddisplaysrc` from Wolf's pinned
# gst-plugin-wayland-display, the same element, binary and Mesa that Wolf uses
# for a Moonlight session -- plus Python GStreamer bindings so
# scripts/measure-wolf-compositor.py can count composited frames, time the
# first one and keep raw frames as proof. Nothing about the compositor is
# reimplemented or substituted.
#
# Build from the REPOSITORY ROOT:
#   docker build --build-arg WOLF_IMAGE=$(docker inspect -f '{{.Image}}' \
#     wolf-ui-next-dev-wolf-1) \
#     -f crates/wolf-ui-rune/scripts/measure-wolf-compositor.Dockerfile \
#     -t wolf-ui-measure-wolf-compositor:dev .
#
# The sidecar is never the measured container: the app gets only the Wayland
# socket, exactly like a Wolf app container gets it from its Moonlight session.
ARG WOLF_IMAGE=ghcr.io/games-on-whales/wolf:stable@sha256:28b525d0d596f17ec3b42fbd76257d1e9c7991c00a0898159c4d357a6cde49f8
FROM ${WOLF_IMAGE}

RUN <<_INSTALL
set -e
export DEBIAN_FRONTEND=noninteractive
apt-get update -y
apt-get install -y --no-install-recommends \
    python3-gi \
    gir1.2-gstreamer-1.0 \
    gir1.2-gst-plugins-base-1.0
rm -rf /var/lib/apt/lists/*
_INSTALL

COPY --chmod=755 crates/wolf-ui-rune/scripts/measure-wolf-compositor.py /usr/local/bin/measure-wolf-compositor.py

# Overridden with `--entrypoint python3` by scripts/measure-wolf.sh; the Wolf
# image entrypoint starts Wolf/supervisord and must not run here.
