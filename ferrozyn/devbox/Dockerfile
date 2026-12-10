# The build and test toolchain for Ferrozyn (a Rust port of ZynAddSubFX with
# the Zyn-Fusion interface, on the AURA framework), in one image, so the host needs nothing
# but Docker. Built and entered through ../devbox.sh.
#
# What is in it, and what it is for:
#   rustup (stable) + rustfmt clippy   the plugin; edition 2024, AURA needs 1.95+
#   x86_64-pc-windows-gnu + mingw-w64  Windows cross-builds of the CLAP/VST3
#   wine64                             running the Windows tests
#   libx11/xcb/xkbcommon/gl/egl/vulkan baseview + Slint (FemtoVG on wgpu or GL)
#   mesa-vulkan-drivers libgl1-mesa-dri  software Vulkan/GL (lavapipe/llvmpipe)
#                                      so the editor renders under Xvfb
#   libfontconfig/freetype             Slint text
#   libasound2 libjack libudev         aura-host (cpal, midir)
#   cmake liblo libfftw3 libmxml zlib  the original C++ ZynAddSubFX, built as
#                                      the reference the port is compared against
#   xvfb xdotool imagemagick           GUI tests and screenshots, private display
#   sox python3-numpy python3-scipy    render comparison and analysis
#   cargo-aura (AURA v0.17.1)          scaffold, build, install, run, preview
#   clap-validator (lxndrbe fork)      0.4.3, newer than the 0.4.2 AURA pins
#   ruby rake bison libuv              Zyn-Fusion's own UI (zest), built from
#                                      _dev_/mruby-zest-build as the visual
#                                      reference for the editor
#   gdb                                debugging the plugin and its hosts
#   python3-markdown wkhtmltopdf       the manual (shared/tools/manual.py)
#   ffmpeg lame                        demo tracks
FROM ubuntu:24.04

ENV DEBIAN_FRONTEND=noninteractive \
    LANG=C.UTF-8 \
    LC_ALL=C.UTF-8

RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      build-essential cmake ninja-build pkg-config git ca-certificates curl \
      xz-utils zip unzip file binutils clang lld \
      mingw-w64 wine64 \
      libx11-dev libx11-xcb-dev libxcursor-dev libxrandr-dev libxi-dev \
      libxcb1-dev libxcb-icccm4-dev libxcb-dri2-0-dev libxcb-render0-dev \
      libxcb-shape0-dev libxcb-xfixes0-dev libxcb-xkb-dev \
      libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev \
      libgl1-mesa-dev libegl1-mesa-dev libgl1-mesa-dri libvulkan-dev \
      mesa-vulkan-drivers vulkan-tools \
      libfontconfig1-dev libfreetype-dev \
      libasound2-dev libjack-jackd2-dev libudev-dev \
      liblo-dev libfftw3-dev libmxml-dev zlib1g-dev \
      xvfb xauth xdotool x11-utils imagemagick \
      sox libsox-fmt-all python3 python3-numpy python3-scipy \
      fonts-dejavu-core fonts-noto-core fontconfig \
 && rm -rf /var/lib/apt/lists/*

# Rust lives in /opt/rust and is read-only at run time. The crate registry and
# git cache go to $CARGO_HOME, which devbox.sh points at a gitignored folder
# beside the plugin so downloads survive the container. The tools installed
# here stay on PATH through /opt/rust/cargo/bin.
ENV RUSTUP_HOME=/opt/rust/rustup \
    PATH=/opt/rust/cargo/bin:$PATH
RUN curl -sSf https://sh.rustup.rs \
      | CARGO_HOME=/opt/rust/cargo sh -s -- -y --no-modify-path \
          --profile minimal --default-toolchain stable \
          --component rustfmt --component clippy \
          --target x86_64-pc-windows-gnu \
 && CARGO_HOME=/opt/rust/cargo cargo install --locked \
      --git https://github.com/LX-Audiolabs/aura --tag v0.17.1 cargo-aura \
 && CARGO_HOME=/opt/rust/cargo cargo install --locked \
      --git https://github.com/lxndrbe/clap-validator \
      --rev 98b2d32795f4a6f5fa2e7aed39c1ccb9f72970e6 clap-validator \
 && rm -rf /opt/rust/cargo/registry /opt/rust/cargo/git \
 && chmod -R a+rX /opt/rust

# A layer of its own, so adding it did not rebuild the Rust toolchain.
RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      ruby rake bison libuv1-dev libglu1-mesa-dev gdb \
      python3-markdown wkhtmltopdf poppler-utils ffmpeg lame \
 && rm -rf /var/lib/apt/lists/*

RUN mkdir -m 1777 /home/dev
ENV HOME=/home/dev \
    WINEDEBUG=-all \
    WINEPREFIX=/home/dev/.wine

WORKDIR /work
CMD ["bash"]
