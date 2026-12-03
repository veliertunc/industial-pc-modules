# Local LLM stack

Two runtimes, both bound to **127.0.0.1** and reached remotely only through `ipc-agentd`
(`/api/v1/llm/*`, bearer-token + TLS), which the Tauri host app uses.

| Runtime | Port | Install | Use |
|---|---|---|---|
| Ollama | 11434 (`/v1` OpenAI-compatible) | `install-ollama.sh <variant>` | default on all variants; model pulls from the host app |
| llama.cpp `llama-server` | 8080 (`/v1`) | `install-llamacpp.sh vulkan` | best throughput for **gpt-oss-120b** on the IPC-13 AI iGPU; built-in web UI for the kiosk |

`llama-server.service` declares `Conflicts=ollama.service` so both never hold a 120B model at once;
the host app's *Services* tab switches between them.

## Model matrix

| Variant | Memory | Default model | Also pulled | Notes |
|---|---|---|---|---|
| IPC-7 | 32 GB | `llama3.2:3b` | `gpt-oss:20b` | 20b runs on CPU/iGPU, ~16 GB RAM |
| IPC-11 | 64 GB | `gpt-oss:20b` | `qwen2.5vl:7b` (vision) | |
| IPC-13 AI | 128 GB unified | `gpt-oss:120b` | `gpt-oss:20b` | needs the GTT kernel params from `ipc-13.env`; ~65 GB weights (MXFP4) |

`install-ollama.sh` skips any model whose memory need exceeds installed RAM and builds an
`ipc-assistant` model (system prompt for operators/maintenance) from the variant default.

### gpt-oss specifics
* Reasoning effort: the host app sends `reasoning_effort` = low/medium/high.
* Reasoning text streams separately (`delta.reasoning_content` on llama.cpp, `delta.reasoning`
  on Ollama); the app shows it in a collapsible "thinking" block.
* llama.cpp needs `--jinja` for the harmony chat template (set in the unit).

## Air-gapped installs
Pull on a connected machine, copy `/var/lib/ollama/models` (or `~/.ollama/models`) to removable
media, then `install-ollama.sh ipc-13 --offline-models /media/usb/models`. For llama.cpp copy the
GGUF files into `/var/lib/llama/cache` and replace `-hf` with `-m /var/lib/llama/cache/<file>.gguf`.

## Quick tests
```bash
curl -s localhost:11434/v1/models | jq '.data[].id'
curl -s localhost:8080/v1/chat/completions -H 'Content-Type: application/json' \
  -d '{"model":"gpt-oss-120b","messages":[{"role":"user","content":"hello"}],"reasoning_effort":"low"}' | jq
```
