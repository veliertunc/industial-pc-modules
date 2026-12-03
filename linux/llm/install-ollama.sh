#!/usr/bin/env bash
# Install Ollama, harden it to loopback, and pull the variant's models.
#   sudo ./install-ollama.sh ipc-13 [--offline-models /path/to/ollama-models-dir]
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
VARIANT="${1:?usage: $0 <ipc-7|ipc-11|ipc-13> [--offline-models DIR]}"; shift
# shellcheck source=/dev/null
source "$HERE/../setup/variants/$VARIANT.env"
OFFLINE=""
[[ "${1:-}" == "--offline-models" ]] && OFFLINE="$2"
[[ $EUID -eq 0 ]] || { echo "run as root" >&2; exit 1; }

if ! command -v ollama >/dev/null; then
  echo "==> Installing Ollama (official installer)"
  curl -fsSL https://ollama.com/install.sh | sh
fi

echo "==> Configuring ollama.service"
install -d /etc/systemd/system/ollama.service.d /var/lib/ollama/models
chown -R ollama:ollama /var/lib/ollama 2>/dev/null || true
sed -e "s|@CTX@|$OLLAMA_CONTEXT_LENGTH|" "$HERE/ollama-override.conf" > /etc/systemd/system/ollama.service.d/ipc.conf
systemctl daemon-reload
systemctl enable ollama
systemctl restart ollama

for i in $(seq 1 30); do curl -sf http://127.0.0.1:11434/api/version >/dev/null && break; sleep 1; done
curl -sf http://127.0.0.1:11434/api/version || { echo "ollama did not start" >&2; exit 1; }

if [[ -n "$OFFLINE" ]]; then
  echo "==> Importing models from $OFFLINE (air-gapped install)"
  cp -a "$OFFLINE"/. /var/lib/ollama/models/
  chown -R ollama:ollama /var/lib/ollama/models
  systemctl restart ollama
fi

mem_gib=$(( $(awk '/MemTotal/ {print $2}' /proc/meminfo) / 1024 / 1024 ))
need_gib() {
  case "$1" in
    gpt-oss:120b*) echo 80 ;;
    gpt-oss:20b*)  echo 20 ;;
    *:7b*|*:8b*)   echo 12 ;;
    *)             echo 6 ;;
  esac
}

for m in $LLM_MODELS; do
  need=$(need_gib "$m")
  if (( mem_gib < need )); then
    echo "WARN: skipping $m (needs ~${need} GiB, system has ${mem_gib} GiB)"
    continue
  fi
  echo "==> ollama pull $m"
  ollama pull "$m"
done

echo "==> Creating ipc-assistant model from $LLM_DEFAULT_MODEL"
TMP=$(mktemp)
sed -e "s|@BASE@|$LLM_DEFAULT_MODEL|" -e "s|@VARIANT@|$VARIANT|" -e "s|@CTX@|$OLLAMA_CONTEXT_LENGTH|" \
  "$HERE/Modelfile.ipc-assistant" > "$TMP"
ollama create ipc-assistant -f "$TMP" || echo "WARN: base model $LLM_DEFAULT_MODEL not present"
rm -f "$TMP"

echo "==> Smoke test (OpenAI-compatible endpoint)"
curl -s http://127.0.0.1:11434/v1/chat/completions -H 'Content-Type: application/json' \
  -d "{\"model\":\"ipc-assistant\",\"messages\":[{\"role\":\"user\",\"content\":\"Reply with OK\"}],\"max_tokens\":64}" \
  | jq -r '.choices[0].message.content // .error' || true
ollama list
