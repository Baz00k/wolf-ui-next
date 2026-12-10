# syntax=docker/dockerfile:1
#
# The Rune launcher image for Wolf UI.
#
# Same GoW runtime base image and entrypoint conventions as the root Dockerfile,
# but the app is built from the standalone `crates/wolf-ui-rune` workspace and
# the runtime drops WebKitGTK, GTK3, appindicator, the Dioxus CLI and the
# WebKit helper wrapper because Rune paints directly through wgpu.
#
# Build from the REPOSITORY ROOT (the app has a `../wolf-api` path dependency):
#   docker build -f crates/wolf-ui-rune/Dockerfile -t wolf-ui-rune:dev .

ARG BASE_APP_IMAGE=ghcr.io/games-on-whales/base-app:edge

# Build on the runtime image so linked library versions match at runtime.
FROM ${BASE_APP_IMAGE} AS chef

ENV HOME=/root \
    CARGO_HOME=/usr/local/cargo \
    RUSTUP_HOME=/usr/local/rustup \
    PATH=/usr/local/cargo/bin:${PATH} \
    CARGO_TARGET_DIR=/app/target

# Rune dlopens libwayland-client and libxkbcommon (wayland-backend `dlopen`),
# so the build needs no -dev headers for them. libudev-dev is for gilrs.
RUN <<_INSTALL_BUILD_DEPS
set -e
if command -v apt-get >/dev/null; then
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -y
    apt-get install -y --no-install-recommends \
        build-essential \
        ca-certificates \
        curl \
        libudev-dev \
        pkg-config
    rm -rf /var/lib/apt/lists/*
elif command -v dnf >/dev/null; then
    dnf install -y --setopt=install_weak_deps=False \
        ca-certificates \
        curl \
        gcc \
        gcc-c++ \
        make \
        systemd-devel \
        pkgconf-pkg-config
    dnf clean all
    rm -rf /var/cache/dnf
else
    echo "Unsupported base image: no supported package manager found." >&2
    exit 1
fi
curl -L --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --no-modify-path --profile minimal --default-toolchain none
_INSTALL_BUILD_DEPS

WORKDIR /app

COPY rust-toolchain.toml ./
RUN rustup toolchain install

FROM chef AS builder

# The workspace has its own Cargo.lock and a `../wolf-api` path dependency.
# `wolf-api` inherits `edition`/`version` from the repo root workspace, so the
# root manifest comes along even though the glob members resolve to wolf-api
# alone at this point.
COPY Cargo.toml ./
COPY crates/wolf-api ./crates/wolf-api
COPY crates/wolf-ui-rune/Cargo.toml crates/wolf-ui-rune/Cargo.lock ./crates/wolf-ui-rune/
RUN mkdir -p crates/wolf-ui-rune/src && printf 'fn main() {}\n' > crates/wolf-ui-rune/src/main.rs

RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,id=wolf-ui-rune-target,target=/app/target \
    cargo build --release --locked --manifest-path crates/wolf-ui-rune/Cargo.toml

# Real sources (and anything else the crate grows, e.g. assets/fonts). Only
# this layer and the final link rerun on app changes. Touch everything: COPY
# preserves host mtimes that are older than the stub build, which would make
# cargo consider the stub binary fresh.
COPY crates/wolf-ui-rune ./crates/wolf-ui-rune
RUN find crates/wolf-ui-rune -type f -exec touch {} +

RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,id=wolf-ui-rune-target,target=/app/target \
    <<_BUILD_APP
set -e
cargo build --release --locked --manifest-path crates/wolf-ui-rune/Cargo.toml
mkdir -p /app/dist
cp /app/target/release/wolf-ui-rune /app/dist/wolf-ui
# Rune's release profile does not strip; symbols are dead weight in the image.
strip /app/dist/wolf-ui
_BUILD_APP

FROM ${BASE_APP_IMAGE} AS runtime

# What Rune needs at runtime: libudev (gilrs), libxkbcommon + libwayland-client
# (dlopened), a Vulkan loader and Mesa (lavapipe/llvmpipe keeps a GPU-less host
# working), the PulseAudio and ALSA client libraries rune-media dlopens for UI
# sounds, and the DejaVu Sans Mono font the theme's mono slot names (the Bai
# Jamjuree text font is embedded in the binary; DejaVu is not). No X11, GTK,
# client-side-decoration, D-Bus or accessibility libraries: the Wolf-only build
# never links or dlopens them. `ldd` on the stripped binary lists only libudev,
# libcap, libgcc_s, libm and libc; the audio libraries are loaded at the first
# sound, not at startup. The base-app image already ships all of these, but
# declare them so a newer image does not silently lose them.
RUN <<_INSTALL_RUNTIME_DEPS
set -e
if command -v apt-get >/dev/null; then
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -y
    apt-get install -y --no-install-recommends \
        ca-certificates \
        fonts-dejavu-mono \
        libasound2t64 \
        libpulse0 \
        libudev1 \
        libvulkan1 \
        libwayland-client0 \
        libxkbcommon0 \
        mesa-vulkan-drivers
    rm -rf /var/lib/apt/lists/*
elif command -v dnf >/dev/null; then
    dnf install -y --setopt=install_weak_deps=False \
        alsa-lib \
        ca-certificates \
        dejavu-sans-mono-fonts \
        libvulkan \
        mesa-vulkan-drivers \
        pulseaudio-libs \
        systemd-libs \
        wayland-client \
        libxkbcommon
    dnf clean all
    rm -rf /var/cache/dnf
else
    echo "Unsupported base image: no supported package manager found." >&2
    exit 1
fi
_INSTALL_RUNTIME_DEPS

ENV PUID=0 \
    PGID=0 \
    UNAME=root

COPY --from=builder /app/dist/wolf-ui /opt/wolf-ui/wolf-ui
RUN ln -s /opt/wolf-ui/wolf-ui /usr/local/bin/wolf-ui

# Same entrypoint contract as the Dioxus image (launcher ./wolf-ui from
# /opt/wolf-ui). The WebKit helper wrapper is intentionally not installed.
COPY --chmod=777 container-overlay/opt/gow/startup-app.sh /opt/gow/startup-app.sh

ARG IMAGE_SOURCE
ARG IMAGE_REVISION
ARG IMAGE_VERSION
LABEL org.opencontainers.image.source=$IMAGE_SOURCE \
      org.opencontainers.image.revision=$IMAGE_REVISION \
      org.opencontainers.image.version=$IMAGE_VERSION
