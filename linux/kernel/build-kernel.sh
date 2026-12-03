#!/usr/bin/env bash
# Build an IPC kernel as Debian packages (linux-image/-headers *.deb) from kernel.org stable.
#
#   ./build-kernel.sh 6.12.58                 # standard kernel
#   ./build-kernel.sh 6.12.58 --rt            # + PREEMPT_RT fragment
#   ./build-kernel.sh 6.12.58 --base /boot/config-$(uname -r)   # start from a distro config
#
# Needs: build-essential bc bison flex libssl-dev libelf-dev dwarves rsync cpio debhelper git
# Output: ./out/linux-image-<ver>-ipc*.deb  (install with: sudo apt install ./out/linux-image-*.deb)
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
KVER="${1:?usage: $0 <kernel version, e.g. 6.12.58> [--rt] [--base CONFIG] [--jobs N]}"; shift
RT=0; BASE=""; JOBS="$(nproc)"
while [[ $# -gt 0 ]]; do
  case "$1" in
    --rt) RT=1; shift ;;
    --base) BASE="$2"; shift 2 ;;
    --jobs) JOBS="$2"; shift 2 ;;
    *) echo "unknown option $1" >&2; exit 1 ;;
  esac
done

WORK="$HERE/work"; OUT="$HERE/out"; SRC="$WORK/linux-$KVER"
mkdir -p "$WORK" "$OUT"

if [[ ! -d "$SRC" ]]; then
  git clone --depth 1 --branch "v$KVER" \
    https://git.kernel.org/pub/scm/linux/kernel/git/stable/linux.git "$SRC"
fi
cd "$SRC"

if [[ -n "$BASE" ]]; then
  cp "$BASE" .config
else
  make x86_64_defconfig
fi
FRAGS=("$HERE/ipc.config")
[[ $RT -eq 1 ]] && FRAGS+=("$HERE/ipc-rt.config")
scripts/kconfig/merge_config.sh -m .config "${FRAGS[@]}"

# Distro configs reference signing certs that are not in the kernel.org tree.
scripts/config --set-str SYSTEM_TRUSTED_KEYS "" --set-str SYSTEM_REVOCATION_KEYS ""
# Debug info roughly triples package size; enable only when you need it.
scripts/config --disable DEBUG_INFO --enable DEBUG_INFO_NONE
make olddefconfig

# Report fragment lines that Kconfig dropped (missing dependency or renamed symbol).
missing=0
for f in "${FRAGS[@]}"; do
  while IFS= read -r line; do
    [[ "$line" =~ ^CONFIG_ ]] || continue
    if ! grep -qxF "$line" .config; then
      echo "WARN: $(basename "$f"): '$line' not set -> $(grep -E "^(# )?${line%%=*}[= ]" .config || echo 'absent')"
      missing=$((missing + 1))
    fi
  done < "$f"
done
echo "fragment check: $missing line(s) not applied"

make -j"$JOBS" bindeb-pkg LOCALVERSION="" KDEB_PKGVERSION="$KVER-1ipc$([[ $RT -eq 1 ]] && echo rt)"
mv ../linux-*.deb "$OUT"/ 2>/dev/null || true
ls -l "$OUT"
