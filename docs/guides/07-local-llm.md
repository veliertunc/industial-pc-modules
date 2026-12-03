# 7. Local LLM setup

Two runtimes are supported. Both listen on **127.0.0.1 only** and are reached remotely
solely through `ipc-agentd` (`/api/v1/llm/*`, TLS + bearer token), which is what the host
app's **AI Assistant** tab uses. Scripts are in `linux/llm/`. The quick reference is
`linux/llm/README.md`.

| Runtime | Port | Best for |
|---|---|---|
| Ollama | 11434 | All variants; model pulls from the host app; simplest to operate |
| llama.cpp `llama-server` (Vulkan) | 8080 | Highest gpt-oss-120b throughput on the IPC-13 AI iGPU; built-in web chat used by the kiosk |

`llama-server.service` conflicts with `ollama.service`: only one of them holds a large model
at a time. Switch between them in the host app's **Services** tab.

## 7.1 Which model fits where

| Variant | RAM | Default | Notes |
|---|---|---|---|
| IPC-7 | 32 GB | `llama3.2:3b` | `gpt-oss:20b` works (≈ 16 GB) but slowly on CPU |
| IPC-11 | 64 GB | `gpt-oss:20b` | Plus `qwen2.5vl:7b` for camera/vision |
| IPC-13 AI | 128 GB unified | `gpt-oss:120b` | ≈ 65 GB MXFP4 weights; needs the GTT setup (§7.2) |

The lists come from `LLM_MODELS` and `LLM_DEFAULT_MODEL` in
`linux/setup/variants/<variant>.env`. `install-ollama.sh` skips any model that needs more
RAM than the unit has.

## 7.2 IPC-13 AI: let the iGPU use the unified memory

By default the GPU can map only a fraction of system RAM, and gpt-oss-120b then falls back to
the CPU. You need two settings:

1. **BIOS:** set the UMA frame buffer to the minimum (for example 512 MB). Memory that is
   carved out as dedicated VRAM can't be shared.
2. **Kernel command line** (set by `provision.sh` from `ipc-13.env`):

   ```
   amd_iommu=off amdgpu.gttsize=112640 ttm.pages_limit=28835840 ttm.page_pool_size=28835840
   ```

   This allows ≈ 110 GiB of GTT. `ttm.pages_limit` counts 4 KiB pages.

Check it after a reboot:

```bash
$ cat /sys/class/drm/card*/device/mem_info_gtt_total | awk '{printf "%.0f GiB\n", $1/2^30}'   # ≈ 110
```

The host app's dashboard shows GTT used/total live (from ipc-sysmond).

## 7.3 Ollama

```bash
# ./linux/llm/install-ollama.sh ipc-13
```

The script:

* installs Ollama with the official installer;
* adds a systemd drop-in (`ollama-override.conf`) that binds to loopback, sets the context
  length from the variant (`OLLAMA_CONTEXT_LENGTH`), keeps the model loaded and limits
  parallelism;
* pulls the variant's models;
* builds `ipc-assistant`, the default model plus an operator/maintenance system prompt
  (`Modelfile.ipc-assistant`).

**Air-gapped units:** pull on a connected machine and copy its models directory (`/var/lib/ollama/models` on a
provisioned unit, `~/.ollama/models` on a workstation) to a USB
stick. Then run:

```bash
# ./linux/llm/install-ollama.sh ipc-13 --offline-models /media/usb/models
```

**Pulling more models later:** use the host app's **Updates → Pull model**
(`POST /api/v1/llm/pull`, which runs as a job with live progress).

## 7.4 llama.cpp (optional, IPC-13 AI)

```bash
# ./linux/llm/install-llamacpp.sh vulkan
```

This builds `llama-server` with the Vulkan backend and installs `llama-server.service`,
which serves `ggml-org/gpt-oss-120b-GGUF` with `--jinja` (needed for gpt-oss's harmony
chat template) on 127.0.0.1:8080. The first start downloads ≈ 65 GB into
`/var/lib/llama/cache`.

**Air-gapped units:** copy the GGUF files there and change `-hf …` to
`-m /var/lib/llama/cache/<file>.gguf` in the unit.

The agent already lists the backend in `agentd.toml` (`[[llm.backends]] name = "llamacpp"`).
The host app's backend selector shows it as up once the service runs.

## 7.5 Test and benchmark

```bash
$ curl -s localhost:11434/v1/models | jq '.data[].id'
$ curl -s localhost:11434/v1/chat/completions -H 'Content-Type: application/json' \
    -d '{"model":"gpt-oss:120b","messages":[{"role":"user","content":"Summarise: DI3 toggled 40 times in 1 min"}],"reasoning_effort":"low"}' | jq -r '.choices[0].message.content'
$ ollama run gpt-oss:120b --verbose "hello" 2>&1 | grep -E 'eval rate|load duration'
$ ollama ps                       # PROCESSOR column must say 100% GPU on IPC-13 AI
```

Record the prompt and generation tokens/s per variant in your release notes. If the
`PROCESSOR` column shows CPU on IPC-13 AI, re-check §7.2.

From the host: open **AI Assistant**, pick the backend and model, and ask. The **Analyse
device logs** button puts the latest events and current metrics into the prompt.

## 7.6 Operating notes

* **Thermals:** sustained 120B inference is the worst-case load for IPC-13 AI. Run the
  thermal soak ([guide 2](02-board-bringup.md), stage 6) with it.
* **Reasoning effort:** `low` for interactive operator questions, `high` for root-cause
  analysis. The app streams the reasoning separately in a collapsible block.
* **Privacy:** prompts never leave the unit. The agent proxies to loopback only, and
  nftables blocks 11434/8080 from both networks.
* **Updates:** pin model tags in `LLM_MODELS`. A re-pull of a moving tag changes behaviour
  without notice.

## Checklist

- [ ] IPC-13 AI: BIOS UMA minimum; GTT ≈ 110 GiB confirmed
- [ ] Variant models present (`ollama list`); `ipc-assistant` built
- [ ] `ollama ps` shows GPU offload (IPC-13 AI)
- [ ] Throughput recorded; thermal soak with inference passed
- [ ] Host app chat works through the agent (TLS + token)
