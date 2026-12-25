#!/usr/bin/env bash
# Prepare a fresh Ubuntu 24.04 (WSL or real) for the Linux leg. Run as root: setup.sh <user>. Safe to re-run.
# Installs build tools, locales (the sort tests need them), Rust, uv, cargo-fuzz and the real libxslt in /opt/judge.
set -euo pipefail
user=${1:-dev}; root=$(cd "$(dirname "$0")/../.." && pwd)
id "$user" 2>/dev/null || useradd -m -s /bin/bash "$user"
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq build-essential pkg-config git curl python3 python3-venv rsync xz-utils bzip2 zlib1g-dev liblzma-dev \
  libgcrypt20-dev cmake ninja-build locales docker.io docker-buildx
locale-gen en_US.UTF-8 en_GB.UTF-8 de_DE.UTF-8 fr_FR.UTF-8 sv_SE.UTF-8
usermod -aG docker "$user"
mkdir -p /opt/judge && chown "$user" /opt/judge
sudo -u "$user" -H bash -euo pipefail <<EOF
command -v ~/.cargo/bin/rustup >/dev/null || curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable -c clippy -c rustfmt
~/.cargo/bin/rustup toolchain install nightly --profile minimal
~/.cargo/bin/cargo install cargo-fuzz --locked
test -x ~/.local/bin/uv || curl -LsSf https://astral.sh/uv/install.sh | sh
bash "$root/harness/linux/build-judge.sh" /opt/judge
EOF
