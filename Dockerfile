# syntax=docker/dockerfile:1

ARG BASE_APP_IMAGE=ghcr.io/games-on-whales/base-app:edge
# Keep the Dioxus CLI version in sync with mise.toml.
ARG DIOXUS_CLI_VERSION=0.7.10

# Build on the runtime image so linked library versions match at runtime.
FROM ${BASE_APP_IMAGE} AS chef

ARG DIOXUS_CLI_VERSION

ENV HOME=/root \
    CARGO_HOME=/usr/local/cargo \
    RUSTUP_HOME=/usr/local/rustup \
    PATH=/usr/local/cargo/bin:/.cargo/bin:${PATH}

RUN <<_INSTALL_BUILD_DEPS
set -e
if command -v apt-get >/dev/null; then
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -y
    apt-get install -y --no-install-recommends \
        build-essential \
        ca-certificates \
        curl \
        libayatana-appindicator3-dev \
        libgtk-3-dev \
        libudev-dev \
        librsvg2-dev \
        libssl-dev \
        libwebkit2gtk-4.1-dev \
        libxdo-dev \
        pkg-config
    rm -rf /var/lib/apt/lists/*
elif command -v dnf >/dev/null; then
    # openssl3-libs: the prebuilt dx binary needs libssl.so.3.
    dnf install -y --setopt=install_weak_deps=False \
        ca-certificates \
        curl \
        gcc \
        gcc-c++ \
        make \
        libayatana-appindicator-gtk3-devel \
        gtk3-devel \
        systemd-devel \
        librsvg2-devel \
        openssl-devel \
        openssl3-libs \
        webkit2gtk4.1-devel \
        libxdo-devel \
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

RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    <<_INSTALL_DX
set -e
curl -L --proto '=https' --tlsv1.2 -sSf https://raw.githubusercontent.com/cargo-bins/cargo-binstall/main/install-from-binstall-release.sh | bash
cargo binstall dioxus-cli --version "${DIOXUS_CLI_VERSION}" --root /.cargo -y --force
cargo binstall cargo-chef --root /.cargo -y --force
_INSTALL_DX

FROM chef AS planner

COPY . .
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS builder

# Separate target caches per base image.
ARG BASE_APP_IMAGE

COPY --from=planner /app/recipe.json recipe.json

RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,id=wolf-ui-target-${BASE_APP_IMAGE},target=/app/target \
    cargo chef cook \
        --profile desktop-release \
        --no-default-features \
        --features desktop \
        --package wolf-ui \
        --recipe-path recipe.json

COPY . .

RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,id=wolf-ui-target-${BASE_APP_IMAGE},target=/app/target \
    <<_BUILD_APP
set -e
dx build --desktop --release --package wolf-ui --locked
mkdir -p /app/dist
cp -a target/dx/wolf-ui/release/linux/app /app/dist/app
test -x /app/dist/app/wolf-ui
_BUILD_APP

FROM ${BASE_APP_IMAGE} AS runtime

RUN <<_INSTALL_RUNTIME_DEPS
set -e
if command -v apt-get >/dev/null; then
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -y
    apt-get install -y --no-install-recommends \
        ca-certificates \
        libayatana-appindicator3-1 \
        libgtk-3-0t64 \
        libudev1 \
        librsvg2-2 \
        libwebkit2gtk-4.1-0 \
        libxdo3
    rm -rf /var/lib/apt/lists/*
elif command -v dnf >/dev/null; then
    # WebKitGTK only recommends the plugins needed for WebAudio on Fedora.
    dnf install -y --setopt=install_weak_deps=False \
        ca-certificates \
        libayatana-appindicator-gtk3 \
        gtk3 \
        gstreamer1-plugins-good \
        systemd-libs \
        librsvg2 \
        webkit2gtk4.1 \
        libxdo
    dnf clean all
    rm -rf /var/cache/dnf
else
    echo "Unsupported base image: no supported package manager found." >&2
    exit 1
fi
_INSTALL_RUNTIME_DEPS

ENV PUID=0 \
    PGID=0 \
    UNAME=root \
    GDK_BACKEND=wayland

COPY --from=builder /app/dist/app /opt/wolf-ui
RUN ln -s /opt/wolf-ui/wolf-ui /usr/local/bin/wolf-ui
COPY --chmod=777 container-overlay/ /
RUN <<_WRAP_WEBKIT_HELPERS
set -e
for helper in /usr/lib/*/webkit2gtk-4.1/WebKitWebProcess \
              /usr/lib/*/webkit2gtk-4.1/WebKitNetworkProcess \
              /usr/lib/*/webkit2gtk-4.1/WebKitGPUProcess \
              /usr/libexec/webkit2gtk-4.1/WebKitWebProcess \
              /usr/libexec/webkit2gtk-4.1/WebKitNetworkProcess \
              /usr/libexec/webkit2gtk-4.1/WebKitGPUProcess; do
    if [ -x "$helper" ] && [ ! -e "$helper.real" ]; then
        mv "$helper" "$helper.real"
        cp /usr/local/bin/webkit-helper-wrapper.sh "$helper"
        chmod 755 "$helper"
    fi
done
_WRAP_WEBKIT_HELPERS

ARG IMAGE_SOURCE
ARG IMAGE_REVISION
ARG IMAGE_VERSION
LABEL org.opencontainers.image.source=$IMAGE_SOURCE \
      org.opencontainers.image.revision=$IMAGE_REVISION \
      org.opencontainers.image.version=$IMAGE_VERSION
