# syntax=docker/dockerfile:1
# Runs every check that does not need Windows. It uses the oldest Rust version
# Tars supports (`rust-version` in Cargo.toml), so raising one means raising both.
FROM rust:1.100.0-slim-trixie

ARG CARGO_DENY_VERSION=0.22.3
ARG CARGO_DENY_SHA256=f035cdae94653ba549241b4ef9e442b35649e9f7f5c1ee462381571763a9ff8c

# Libraries GPUI needs to build on Linux.
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        build-essential \
        ca-certificates \
        curl \
        git \
        libfontconfig-dev \
        libwayland-dev \
        libx11-xcb-dev \
        libxcb-randr0-dev \
        libxcb-xfixes0-dev \
        libxkbcommon-dev \
        libxkbcommon-x11-dev \
        pkg-config \
    && rm -rf /var/lib/apt/lists/*

RUN rustup component add clippy rustfmt

RUN set -eu; \
    name="cargo-deny-${CARGO_DENY_VERSION}-x86_64-unknown-linux-musl"; \
    curl -fsSL -o /tmp/deny.tar.gz "https://github.com/EmbarkStudios/cargo-deny/releases/download/${CARGO_DENY_VERSION}/${name}.tar.gz"; \
    echo "${CARGO_DENY_SHA256}  /tmp/deny.tar.gz" | sha256sum -c -; \
    tar -xzf /tmp/deny.tar.gz -C /usr/local/bin --strip-components=1 "${name}/cargo-deny"; \
    rm /tmp/deny.tar.gz

# Use the image's Rust, not the channel in rust-toolchain.toml.
ENV RUSTUP_TOOLCHAIN=1.100.0 \
    CARGO_HOME=/cache/cargo \
    CARGO_TARGET_DIR=/cache/target \
    CARGO_INCREMENTAL=0 \
    CARGO_TERM_COLOR=always

RUN useradd --create-home tars \
    && mkdir -p /cache/cargo /cache/target \
    && chown -R tars:tars /cache
USER tars
WORKDIR /work

COPY --chmod=755 docker/check.sh /usr/local/bin/check
CMD ["check"]
