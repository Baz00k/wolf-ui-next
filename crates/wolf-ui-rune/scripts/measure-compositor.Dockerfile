# Headless Wayland compositor used by scripts/measure.sh.
#
# The apps under test never get a Moonlight/Wolf Wayland surface here, so this
# sidecar image runs wlroots' headless backend and lets the harness screencopy
# the result. It is deliberately NOT the measured container: the app container
# only sees the Wayland socket, so sway/grim never pollute its process list.
#
# Build: docker build -f crates/wolf-ui-rune/scripts/measure-compositor.Dockerfile \
#          -t wolf-ui-measure-compositor:dev .
# Context: the repository root.
ARG BASE_APP_IMAGE=ghcr.io/games-on-whales/base-app:edge
FROM ${BASE_APP_IMAGE}

RUN <<_INSTALL
set -e
export DEBIAN_FRONTEND=noninteractive
apt-get update -y
apt-get install -y --no-install-recommends grim jq
rm -rf /var/lib/apt/lists/*
_INSTALL

COPY crates/wolf-ui-rune/scripts/measure-sway.conf /etc/sway/measure.conf
COPY --chmod=755 crates/wolf-ui-rune/scripts/measure-compositor.sh /usr/local/bin/measure-compositor

# WLR_BACKENDS=headless: no DRM, no input devices.
# WLR_RENDERER=pixman: deterministic software compositing, no GPU needed.
ENV XDG_RUNTIME_DIR=/run/xdg \
    WLR_BACKENDS=headless \
    WLR_RENDERER=pixman \
    WLR_LIBINPUT_NO_DEVICES=1 \
    WLR_HEADLESS_OUTPUTS=1 \
    SWAYSOCK=/run/xdg/sway.socket

RUN mkdir -p /run/xdg && chmod 700 /run/xdg

# The GoW entrypoint runs `bash -c "$@"`, so the command must be ONE argument.
CMD ["exec /usr/local/bin/measure-compositor"]
