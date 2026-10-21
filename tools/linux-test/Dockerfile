# `cargo xtask linux-test`: the Linux leg of pipeui-surface and pipeui-sys,
# run in a container. Rust at rust-toolchain.toml's version, and Mesa's
# lavapipe (software Vulkan) so wgpu has an adapter without a GPU. lavapipe
# exports DMA-BUFs through /dev/udmabuf, which the container is given: it
# runs in the Lima VM lima.yaml describes, since Docker Desktop's kernel has
# no udmabuf driver.
FROM rust:1.97.1-trixie

RUN apt-get update \
 && apt-get install -y --no-install-recommends mesa-vulkan-drivers libvulkan1 \
 && rm -rf /var/lib/apt/lists/*

RUN rustup component add llvm-tools rustfmt clippy

ARG LLVM_COV=0.8.7
RUN curl -LsSf "https://github.com/taiki-e/cargo-llvm-cov/releases/download/v${LLVM_COV}/cargo-llvm-cov-$(uname -m)-unknown-linux-gnu.tar.gz" \
  | tar xzf - -C /usr/local/cargo/bin

# Software Vulkan only: the container has no GPU.
ENV VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json
