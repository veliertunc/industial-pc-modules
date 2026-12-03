#!/usr/bin/env bash
# Create the fleet certificate authority used to sign every device's agent certificate.
# Keep ca.key offline. Give ca.crt to the Tauri host app (Devices -> CA certificate).
#   ./fleet-ca.sh ./fleet-ca "ACME Plant 1 IPC fleet"
set -euo pipefail
DIR="${1:-fleet-ca}"; NAME="${2:-IPC Fleet CA}"
mkdir -p "$DIR"; chmod 700 "$DIR"
[[ -f "$DIR/ca.key" ]] && { echo "$DIR/ca.key exists - refusing to overwrite"; exit 1; }
openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes \
  -keyout "$DIR/ca.key" -out "$DIR/ca.crt" -days 3650 -sha256 -subj "/CN=$NAME" \
  -addext "basicConstraints=critical,CA:TRUE,pathlen:0" -addext "keyUsage=critical,keyCertSign,cRLSign"
chmod 600 "$DIR/ca.key"
echo "CA created: $DIR/ca.crt (distribute) / $DIR/ca.key (secret)"
echo "Provision devices with: sudo linux/setup/provision.sh <variant> --ca-dir $DIR"
