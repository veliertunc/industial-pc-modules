#!/usr/bin/env bash
# Provision an IPC unit (Debian 12 / Ubuntu 24.04, x86_64) for a given variant.
#
#   sudo ./provision.sh ipc-13 [--serial SN123] [--mgmt-ip 192.168.250.10/24] [--mgmt-gw 192.168.250.1]
#                              [--ca-dir /path/to/fleet-ca] [--update-pub update-ed25519.pub]
#                              [--bin-dir ../target/release] [--kiosk-url URL] [--no-kiosk]
#
# Idempotent: safe to re-run. Prints a newly generated API token once (store it in the host app).
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
LINUX_DIR="$(cd "$HERE/.." && pwd)"

die() { echo "ERROR: $*" >&2; exit 1; }
log() { echo -e "\e[1;34m==>\e[0m $*"; }

[[ $EUID -eq 0 ]] || die "run as root"
VARIANT="${1:-}"; shift || true
[[ -f "$HERE/variants/$VARIANT.env" ]] || die "usage: $0 <ipc-7|ipc-11|ipc-13> [options]"
# shellcheck source=/dev/null
source "$HERE/variants/$VARIANT.env"

SERIAL="$(cat /sys/class/dmi/id/product_serial 2>/dev/null || hostname)"
MGMT_ADDRESS="192.168.250.10/24"; MGMT_GW=""; CA_DIR=""; UPDATE_PUB=""
BIN_DIR="$LINUX_DIR/target/release"; KIOSK=1; KIOSK_URL="http://127.0.0.1:8080"
while [[ $# -gt 0 ]]; do
  case "$1" in
    --serial) SERIAL="$2"; shift 2 ;;
    --mgmt-ip) MGMT_ADDRESS="$2"; shift 2 ;;
    --mgmt-gw) MGMT_GW="$2"; shift 2 ;;
    --ca-dir) CA_DIR="$2"; shift 2 ;;
    --update-pub) UPDATE_PUB="$2"; shift 2 ;;
    --bin-dir) BIN_DIR="$2"; shift 2 ;;
    --kiosk-url) KIOSK_URL="$2"; shift 2 ;;
    --no-kiosk) KIOSK=0; shift ;;
    *) die "unknown option $1" ;;
  esac
done

export DEBIAN_FRONTEND=noninteractive

# ------------------------------------------------------------------------------ packages
log "Installing base packages"
apt-get update -q
apt-get install -y -q --no-install-recommends \
  ca-certificates curl openssl jq sqlite3 nftables avahi-daemon chrony \
  smartmontools lm-sensors pciutils usbutils ethtool i2c-tools \
  policykit-1 systemd-timesyncd- \
  zstd tar gzip || apt-get install -y -q polkitd
if [[ $KIOSK -eq 1 ]]; then
  apt-get install -y -q --no-install-recommends cage chromium fonts-dejavu-core || \
    apt-get install -y -q --no-install-recommends cage chromium-browser fonts-dejavu-core
fi
# mcumgr (Go SMP client) used for supervisor DFU
if ! command -v mcumgr >/dev/null; then
  if command -v go >/dev/null || apt-get install -y -q golang-go; then
    GOBIN=/usr/local/bin go install github.com/apache/mynewt-mcumgr-cli/mcumgr@latest || \
      echo "WARN: mcumgr install failed - MCU DFU unavailable until installed"
  fi
fi

# ------------------------------------------------------------------------------ users/dirs
log "Users and directories"
getent group ipc >/dev/null || groupadd --system ipc
id ipc >/dev/null 2>&1 || useradd --system --gid ipc --groups dialout --home-dir /var/lib/ipc --shell /usr/sbin/nologin ipc
install -D -m 0644 "$LINUX_DIR/systemd/ipc-tmpfiles.conf" /usr/lib/tmpfiles.d/ipc.conf
systemd-tmpfiles --create /usr/lib/tmpfiles.d/ipc.conf
install -d -m 0755 /etc/ipc /etc/ipc/tls

# ------------------------------------------------------------------------------ binaries
log "Installing daemons from $BIN_DIR"
for b in ipc-sysmond ipc-iod ipc-agentd; do
  [[ -x "$BIN_DIR/$b" ]] || die "$BIN_DIR/$b missing - build with: cd linux && cargo build --release"
  install -m 0755 "$BIN_DIR/$b" /usr/bin/$b
done

# ------------------------------------------------------------------------------ config
log "Configuration"
for f in agentd.toml iod.toml sysmond.toml; do
  [[ -f /etc/ipc/$f ]] || install -m 0644 "$LINUX_DIR/config/$f" /etc/ipc/$f
done
cat > /etc/ipc/device.toml <<EOF
variant = "$VARIANT"
serial = "$SERIAL"
display = "$DISPLAY_DESC"
EOF
install -m 0644 "$LINUX_DIR/udev/99-ipc-supervisor.rules" /etc/udev/rules.d/
install -D -m 0644 "$LINUX_DIR/config/polkit/50-ipc-power.rules" /etc/polkit-1/rules.d/50-ipc-power.rules
install -m 0644 "$LINUX_DIR/config/avahi/ipc-agent.service" /etc/avahi/services/
udevadm control --reload && udevadm trigger --subsystem-match=tty || true

# Variant-specific supervisor settings: ipc-iod pushes [mcu_settings] after every MCU connect.
echo "FAN_PRESENT=$FAN_PRESENT" > /etc/ipc/hardware.env
if ! grep -q '^\[mcu_settings\]' /etc/ipc/iod.toml; then
  printf '\n[mcu_settings]\nfan_present = %s\nvin_low_mv = %s\n' "$FAN_PRESENT" "${MCU_VIN_LOW_MV:-8500}" >> /etc/ipc/iod.toml
fi

# API token (only the hash is stored)
if [[ ! -s /etc/ipc/tokens.sha256 ]]; then
  TOKEN="$(openssl rand -hex 32)"
  printf '%s' "$TOKEN" | sha256sum | cut -d' ' -f1 > /etc/ipc/tokens.sha256
  chmod 0600 /etc/ipc/tokens.sha256
  NEW_TOKEN="$TOKEN"
fi

# Update-bundle verification key
if [[ -n "$UPDATE_PUB" ]]; then install -m 0644 "$UPDATE_PUB" /etc/ipc/update-ed25519.pub; fi
[[ -f /etc/ipc/update-ed25519.pub ]] || echo "WARN: /etc/ipc/update-ed25519.pub missing - signed bundles will be rejected"

# ------------------------------------------------------------------------------ TLS
log "TLS certificate"
MGMT_IP="${MGMT_ADDRESS%/*}"
HOST="$(hostname)"
if [[ ! -f /etc/ipc/tls/agent.crt ]]; then
  SAN="DNS:$HOST,DNS:$HOST.local,IP:$MGMT_IP"
  openssl req -new -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes \
    -keyout /etc/ipc/tls/agent.key -out /tmp/agent.csr -subj "/CN=$HOST/O=IPC/serialNumber=$SERIAL" \
    -addext "subjectAltName=$SAN"
  if [[ -n "$CA_DIR" && -f "$CA_DIR/ca.key" ]]; then
    openssl x509 -req -in /tmp/agent.csr -CA "$CA_DIR/ca.crt" -CAkey "$CA_DIR/ca.key" -CAcreateserial \
      -days 1825 -sha256 -copy_extensions copyall -out /etc/ipc/tls/agent.crt
    echo "certificate signed by fleet CA"
  else
    openssl x509 -req -in /tmp/agent.csr -signkey /etc/ipc/tls/agent.key -days 1825 -sha256 \
      -copy_extensions copyall -out /etc/ipc/tls/agent.crt
    echo "WARN: self-signed certificate (use --ca-dir for fleet CA; host app must use insecure mode)"
  fi
  rm -f /tmp/agent.csr
  chmod 0600 /etc/ipc/tls/agent.key
fi

# ------------------------------------------------------------------------------ network
log "Network (mgmt0 = $MGMT_ADDRESS, plant0 = DHCP)"
install -m 0644 "$HERE/network/10-mgmt0.link" "$HERE/network/11-plant0.link" /etc/systemd/network/
[[ -n "${MGMT_PCI_PATH:-}" ]] && sed -i "s|^Path=.*|Path=$MGMT_PCI_PATH|" /etc/systemd/network/10-mgmt0.link
[[ -n "${PLANT_PCI_PATH:-}" ]] && sed -i "s|^Path=.*|Path=$PLANT_PCI_PATH|" /etc/systemd/network/11-plant0.link
GW_LINE=""; [[ -n "$MGMT_GW" ]] && GW_LINE="Gateway=$MGMT_GW"
sed -e "s|@MGMT_ADDRESS@|$MGMT_ADDRESS|" -e "s|@MGMT_GATEWAY_LINE@|$GW_LINE|" \
  "$HERE/network/20-mgmt0.network" > /etc/systemd/network/20-mgmt0.network
install -m 0644 "$HERE/network/21-plant0.network" /etc/systemd/network/
systemctl enable systemd-networkd systemd-resolved 2>/dev/null || systemctl enable systemd-networkd
install -m 0755 "$HERE/nftables.conf" /etc/nftables.conf
systemctl enable nftables

# ------------------------------------------------------------------------------ system tuning
log "Journald, watchdog, kernel cmdline"
install -d /etc/systemd/journald.conf.d /etc/systemd/system.conf.d
cat > /etc/systemd/journald.conf.d/ipc.conf <<'EOF'
[Journal]
Storage=persistent
SystemMaxUse=1G
MaxRetentionSec=30day
Compress=yes
EOF
# Module hardware watchdog (iTCO / sp5100_tco) as a second line behind the supervisor MCU
cat > /etc/systemd/system.conf.d/ipc-watchdog.conf <<'EOF'
[Manager]
RuntimeWatchdogSec=30s
RebootWatchdogSec=5min
EOF
if [[ -n "$KERNEL_CMDLINE_EXTRA" && -f /etc/default/grub ]]; then
  if ! grep -q "ipc-variant" /etc/default/grub; then
    sed -i "s|^GRUB_CMDLINE_LINUX_DEFAULT=\"\(.*\)\"|GRUB_CMDLINE_LINUX_DEFAULT=\"\1 $KERNEL_CMDLINE_EXTRA\"  # ipc-variant|" /etc/default/grub
    update-grub || true
  fi
fi

# ------------------------------------------------------------------------------ kiosk
if [[ $KIOSK -eq 1 ]]; then
  log "Kiosk on $DISPLAY_DESC"
  id kiosk >/dev/null 2>&1 || useradd --create-home --groups video,input,render --shell /usr/sbin/nologin kiosk
  cat > /etc/ipc/kiosk.env <<EOF
KIOSK_URL=$KIOSK_URL
EOF
  install -m 0644 "$LINUX_DIR/systemd/ipc-kiosk.service" /etc/systemd/system/
  systemctl set-default graphical.target
  systemctl enable ipc-kiosk.service
fi

# ------------------------------------------------------------------------------ services
log "Enabling services"
install -m 0644 "$LINUX_DIR"/systemd/ipc-{sysmond,iod,agentd}.service /etc/systemd/system/
systemctl daemon-reload
systemctl enable --now avahi-daemon ipc-sysmond ipc-iod ipc-agentd
systemctl restart avahi-daemon ipc-agentd

log "Done. Variant=$VARIANT serial=$SERIAL mgmt=$MGMT_ADDRESS"
echo "TLS fingerprint: $(openssl x509 -in /etc/ipc/tls/agent.crt -noout -fingerprint -sha256 | cut -d= -f2)"
if [[ -n "${NEW_TOKEN:-}" ]]; then
  echo
  echo "API token (shown ONCE - add it to the host app):"
  echo "  $NEW_TOKEN"
fi
echo "Next: sudo $LINUX_DIR/llm/install-ollama.sh $VARIANT"
