#!/usr/bin/env bash
# Build llama.cpp's llama-server and run gpt-oss-120b (MXFP4 GGUF) on 127.0.0.1:8080.
# Recommended for the IPC-13 AI variant (128 GB unified memory, Vulkan on the Radeon iGPU).
#
#   sudo ./install-llamacpp.sh [vulkan|rocm|cuda|cpu] [hf-repo]
#   default: vulkan ggml-org/gpt-oss-120b-GGUF
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
BACKEND="${1:-vulkan}"
HF_REPO="${2:-ggml-org/gpt-oss-120b-GGUF}"
PREFIX=/opt/llama.cpp
[[ $EUID -eq 0 ]] || { echo "run as root" >&2; exit 1; }

echo "==> Build dependencies ($BACKEND)"
apt-get update -q
apt-get install -y -q build-essential cmake git pkg-config libcurl4-openssl-dev libssl-dev
case "$BACKEND" in
  vulkan) apt-get install -y -q libvulkan-dev glslc mesa-vulkan-drivers vulkan-tools; CMAKE_FLAGS="-DGGML_VULKAN=ON" ;;
  rocm)   CMAKE_FLAGS="-DGGML_HIP=ON" ;;    # requires ROCm installed beforehand
  cuda)   CMAKE_FLAGS="-DGGML_CUDA=ON" ;;   # requires CUDA toolkit installed beforehand
  cpu)    CMAKE_FLAGS="" ;;
  *) echo "unknown backend $BACKEND" >&2; exit 1 ;;
esac

SRC=/usr/local/src/llama.cpp
if [[ -d $SRC/.git ]]; then git -C $SRC pull --ff-only; else git clone --depth 1 https://github.com/ggml-org/llama.cpp $SRC; fi
cmake -S $SRC -B $SRC/build -DCMAKE_BUILD_TYPE=Release -DLLAMA_CURL=ON -DCMAKE_INSTALL_PREFIX=$PREFIX $CMAKE_FLAGS
cmake --build $SRC/build -j"$(nproc)" --target llama-server
install -D -m 0755 $SRC/build/bin/llama-server $PREFIX/bin/llama-server
# shared libs (ggml backends) next to the binary
find $SRC/build/bin -maxdepth 1 -name '*.so*' -exec install -m 0644 {} $PREFIX/bin/ \; || true

echo "==> Service user and model cache"
id llm >/dev/null 2>&1 || useradd --system --home-dir /var/lib/llama --create-home --groups video,render --shell /usr/sbin/nologin llm
install -d -o llm -g llm /var/lib/llama/cache
cat > /etc/ipc/llama-server.env <<EOF
LLAMA_HF_REPO=$HF_REPO
LLAMA_CTX=32768
LLAMA_ALIAS=gpt-oss-120b
LLAMA_CACHE=/var/lib/llama/cache
EOF
install -m 0644 "$HERE/llama-server.service" /etc/systemd/system/
systemctl daemon-reload
systemctl enable --now llama-server
echo "First start downloads ~65 GB into /var/lib/llama/cache - follow with: journalctl -fu llama-server"
echo "Then test: curl -s http://127.0.0.1:8080/v1/models | jq"
