# The build and test toolchain for Harpulse (Rust, on the AURA framework), in
# one image, so the host needs nothing but Podman. Built and entered through
# ../devbox.sh.
#
#   rustup (stable) + rustfmt clippy     the plugin; AURA needs 1.95+
#   libx11/xcb/xkbcommon/gl/egl/vulkan   baseview + Slint (FemtoVG on wgpu)
#   mesa-vulkan-drivers libgl1-mesa-dri  software Vulkan/GL, so the editor
#                                        renders under Xvfb
#   xvfb xdotool imagemagick             GUI tests on a private display
#   clap-validator (lxndrbe fork)        does not hang on preset discovery
#   python3-markdown wkhtmltopdf         the manual (shared/tools/manual.py)
#   mingw-w64 wine64                     the Windows build and its tests
#   the Apple targets                    `cargo check` of the macOS code; it is
#                                        built on GitHub's macOS runners only
FROM docker.io/library/ubuntu:24.04

ENV DEBIAN_FRONTEND=noninteractive \
    LANG=C.UTF-8 \
    LC_ALL=C.UTF-8

RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      build-essential cmake ninja-build pkg-config git ca-certificates curl \
      xz-utils zip unzip file binutils clang lld gdb \
      libx11-dev libx11-xcb-dev libxcursor-dev libxrandr-dev libxi-dev \
      libxcb1-dev libxcb-icccm4-dev libxcb-dri2-0-dev libxcb-render0-dev \
      libxcb-shape0-dev libxcb-xfixes0-dev libxcb-xkb-dev \
      libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev \
      libgl1-mesa-dev libegl1-mesa-dev libgl1-mesa-dri libvulkan-dev \
      mesa-vulkan-drivers \
      libfontconfig1-dev libfreetype-dev \
      xvfb xauth xdotool x11-utils imagemagick openbox \
      python3 python3-markdown wkhtmltopdf poppler-utils \
      fonts-dejavu-core fonts-noto-core fontconfig \
 && rm -rf /var/lib/apt/lists/*

# Rust lives in /opt/rust and is read-only at run time. The crate registry goes
# to $CARGO_HOME, which devbox.sh points at a gitignored folder.
ENV RUSTUP_HOME=/opt/rust/rustup \
    PATH=/opt/rust/cargo/bin:$PATH
RUN curl -sSf https://sh.rustup.rs \
      | CARGO_HOME=/opt/rust/cargo sh -s -- -y --no-modify-path \
          --profile minimal --default-toolchain stable \
          --component rustfmt --component clippy \
 && CARGO_HOME=/opt/rust/cargo cargo install --locked \
      --git https://github.com/lxndrbe/clap-validator \
      --rev 98b2d32795f4a6f5fa2e7aed39c1ccb9f72970e6 clap-validator \
 && rm -rf /opt/rust/cargo/registry /opt/rust/cargo/git \
 && chmod -R a+rX /opt/rust

# Layers of their own, so that adding them did not rebuild the ones above.
RUN apt-get update \
 && apt-get install -y --no-install-recommends mingw-w64 wine64 \
 && rm -rf /var/lib/apt/lists/*
# Windows has a Rust of its own: later ones (1.101 does) keep thread-locals the way
# Windows does it, which wine 9 gets wrong for a plugin loaded by a running host. It
# crashes at once, here in the tests and for anyone who runs the plugin in wine.
ENV WINDOWS_RUST=1.96.0
RUN export CARGO_HOME=/opt/rust/cargo \
 && rustup target add aarch64-apple-darwin x86_64-apple-darwin \
 && rustup toolchain install "$WINDOWS_RUST" --profile minimal --target x86_64-pc-windows-gnu \
 && chmod -R a+rX /opt/rust

RUN mkdir -m 1777 /home/dev
ENV HOME=/home/dev \
    WINEDEBUG=-all \
    WINEPREFIX=/home/dev/.wine

WORKDIR /work
CMD ["bash"]
