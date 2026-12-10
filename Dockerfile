# syntax=docker/dockerfile:1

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

# Separate target caches per base image.
ARG BASE_APP_IMAGE

# Build the dependencies against stub sources first, so only app changes rerun
# the long Rune build. Every workspace member needs a manifest and a target for
# `--locked` to accept the lock file; wolf-api is small and comes in whole.
COPY Cargo.toml Cargo.lock ./
COPY crates/wolf-api ./crates/wolf-api
COPY crates/wolf-api-gen/Cargo.toml ./crates/wolf-api-gen/
COPY crates/wolf-ui/Cargo.toml ./crates/wolf-ui/
RUN <<_STUB_SOURCES
set -e
for crate in wolf-api-gen wolf-ui; do
    mkdir -p "crates/${crate}/src"
    printf 'fn main() {}\n' > "crates/${crate}/src/main.rs"
done
_STUB_SOURCES

RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,id=wolf-ui-target-${BASE_APP_IMAGE},target=/app/target \
    cargo build --release --locked --package wolf-ui

# Real sources and assets. Touch everything: COPY preserves host mtimes that
# are older than the stub build, which would make cargo consider the stub
# binary fresh.
COPY crates/wolf-ui/src ./crates/wolf-ui/src
COPY crates/wolf-ui/assets ./crates/wolf-ui/assets
RUN find crates/wolf-ui -type f -exec touch {} +

RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,id=wolf-ui-target-${BASE_APP_IMAGE},target=/app/target \
    <<_BUILD_APP
set -e
cargo build --release --locked --package wolf-ui
mkdir -p /app/dist
cp /app/target/release/wolf-ui /app/dist/wolf-ui
# The release profile does not strip; symbols are dead weight in the image.
strip /app/dist/wolf-ui
_BUILD_APP

FROM ${BASE_APP_IMAGE} AS runtime

# What Rune needs at runtime: libudev (gilrs), libxkbcommon + libwayland-client
# (dlopened), a Vulkan loader and Mesa (lavapipe/llvmpipe keeps a GPU-less host
# working), the PulseAudio and ALSA client libraries rune-media dlopens for UI
# sounds, and the DejaVu Sans Mono font the theme's mono slot names (the Bai
# Jamjuree text font is embedded in the binary; DejaVu is not). No X11, GTK,
# client-side-decoration, D-Bus or accessibility libraries: the Wolf-only build
# never links or dlopens them. The base-app image already ships most of these,
# but declare them so a newer image does not silently lose them.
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
        libwayland-client \
        libxkbcommon \
        mesa-vulkan-drivers \
        pulseaudio-libs \
        systemd-libs \
        vulkan-loader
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
# Entrypoint: sources Wolf's launch-comp.sh and runs `launcher ./wolf-ui`.
COPY --chmod=755 container-overlay/opt/gow/startup-app.sh /opt/gow/startup-app.sh

ARG IMAGE_SOURCE
ARG IMAGE_REVISION
ARG IMAGE_VERSION
LABEL org.opencontainers.image.source=$IMAGE_SOURCE \
      org.opencontainers.image.revision=$IMAGE_REVISION \
      org.opencontainers.image.version=$IMAGE_VERSION
