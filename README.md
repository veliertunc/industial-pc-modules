# Industrial PC Modules — IPC-7 / IPC-11 / IPC-13

A complete reference stack for a family of panel-mount industrial PCs, including
local-AI variants that run open-weight LLMs (`gpt-oss-120b`, `gpt-oss-20b`, …)
fully on-device through **Ollama** and **llama.cpp**.

| Variant | Display | Compute (reference) | Memory | Local LLM target |
|---|---|---|---|---|
| **IPC-7**  | 7.0" 1280×800 LVDS, PCAP touch | COM-HPC Client Size A, 15–28 W, fanless | 32 GB DDR5 | `gpt-oss:20b`, 3–8B models |
| **IPC-11** | 11.6" 1920×1080 eDP, PCAP touch | COM-HPC Client Size B, 28–45 W | 64 GB DDR5 | `gpt-oss:20b` (fast), vision models |
| **IPC-13 AI** | 13.3" 1920×1080 eDP, PCAP touch | COM-HPC Client, 128 GB unified-memory APU class (55–120 W) | 128 GB | **`gpt-oss:120b`** + `gpt-oss:20b` |

Every variant has **4× USB 3.2 Gen1 Type-A**, **2× 2.5GbE (Intel i226-IT)**,
9–36 V DC input (IPC-13 AI: 18–36 V), 8 isolated digital inputs, 4 isolated
high-side outputs, and an STM32G4 **supervisor MCU** that owns power sequencing,
a host watchdog, fan/backlight control, USB port power, and the industrial I/O.

## Repository layout

```
docs/                     Architecture, protocols (MCU link, daemon IPC, REST API), security
docs/guides/              Step-by-step guides: KiCad capture, bring-up, firmware, kernel, provisioning, config, LLM, updates
hardware/                 Block diagrams, power budget, SKiDL schematic sources (netlist/BOM generator)
hardware/kicad/           Generated KiCad 9/10 hierarchical schematic projects, one per variant
firmware/supervisor/      Zephyr RTOS firmware for the STM32G474 supervisor (MCUboot + mcumgr DFU)
linux/
  crates/                 Rust workspace: ipc-proto, ipc-common, ipc-sysmond, ipc-iod, ipc-agentd
  systemd/ udev/ config/  Units, udev rules, tmpfiles, polkit, avahi, default configs
  kernel/                 Kernel config fragments (+ PREEMPT_RT) and .deb build script
  setup/                  Provisioning (provision.sh + per-variant env), networkd, nftables, kiosk
  llm/                    Ollama + llama.cpp installers, systemd units, Modelfile, model matrix
  packaging/              Build, .deb packaging, signed update bundles, key generation
host-app/                 Tauri v2 desktop app (Windows/macOS/Linux) — fleet monitor, updates, LLM chat
```

## How the pieces talk

```
 Host PC (Tauri app) ──HTTPS/TCP 8443 (bearer token, fleet CA)──► ipc-agentd  (eth "mgmt0")
                                                                      │
       ┌──────────────── SQLite /var/lib/ipc/ipc.db (WAL) ◄───────────┤ reads
       │                                                              │
  ipc-sysmond (system metrics, alerts)       ipc-iod ◄── /run/ipc/iod.sock (JSON lines)
       │ writes metrics/events                │ writes IO events + MCU telemetry
       └──────────────────────────────────────┤
                                              │ USB CDC-ACM #0  (/dev/ipc-mcu, JSON lines)
                                    STM32G474 supervisor MCU
                                              │ USB CDC-ACM #1  (/dev/ipc-mcu-smp, SMP / mcumgr DFU)
 ipc-agentd ── /v1/chat/completions proxy ──► Ollama :11434  |  llama-server :8080  (127.0.0.1 only)
```

See [docs/architecture.md](docs/architecture.md) for the full design and
[docs/protocol.md](docs/protocol.md) for every wire format.

## Quick start

1. **Hardware**: read [hardware/README.md](hardware/README.md). Open
   `hardware/kicad/ipc-13/ipc-13.kicad_pro` in KiCad, or regenerate the projects with
   `python hardware/schematics/kicad_export.py` (netlist/BOM: `ipc_carrier.py --variant ipc-13`).
2. **Firmware** — `west build -b nucleo_g474re --sysbuild firmware/supervisor` (Zephyr v3.7 LTS),
   see [firmware/supervisor/README.md](firmware/supervisor/README.md).
3. **Linux daemons** — `cd linux && cargo build --release` (on Linux / cross to x86_64-unknown-linux-gnu),
   then `sudo linux/setup/provision.sh ipc-13`.
4. **LLM** — `sudo linux/llm/install-ollama.sh ipc-13` (optionally `install-llamacpp.sh`).
5. **Host app** — `cd host-app && npm install && npm run tauri dev`.

The full procedures, in order, are in **[docs/guides/](docs/guides/README.md)**:

1. KiCad capture
2. board bring-up
3. supervisor firmware
4. embedded kernel
5. OS provisioning
6. device configuration
7. local LLM
8. fleet and updates
9. troubleshooting

## Status / honesty notes

* The schematics are a **reference design expressed as SKiDL code** (logical netlist + BOM), exported
  to KiCad projects that were checked with KiCad 10.0.6 `kicad-cli`: the netlist is identical to
  SKiDL and ERC reports 0 errors. Symbols are generated boxes with logical pin numbers.
  IC pin *numbers* in the generated netlist are logical placeholders; pin *names* and
  connectivity are the design intent. An EE must capture into KiCad with vendor symbols,
  verify against the PICMG COM-HPC spec and each datasheet, and review before fabrication.
* The firmware targets Zephyr v3.7 LTS and a NUCLEO-G474RE for bring-up; the carrier
  board uses the same pin map (`firmware/supervisor/boards/nucleo_g474re.overlay`).
* Rust: the Linux workspace builds, passes `cargo test` and `cargo clippy` (no warnings) and was
  smoke-tested end-to-end (sysmond + iod + agentd, plain-HTTP mode) on Ubuntu 26.04; the Tauri
  backend builds and is clippy-clean on Windows (MSVC). Linux daemons are Linux-only.
* The kernel config fragments were checked against v6.12.120 Kconfig (every line applies; with
  PREEMPT_RT, i915 drops out by design). A full kernel compile and boot was not run here.
* Not yet verified on hardware: MCU link, DFU, the LLM proxy against a running model, the
  kernel on a real module.

Licensed under Apache-2.0 (see [LICENSE](LICENSE)).
