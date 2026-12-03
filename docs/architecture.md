# System architecture

## 1. Goals

* One carrier-board design, three mechanical/display variants (7", 11.6", 13.3").
* Industrial robustness: wide DC input, isolated I/O, independent supervisor MCU with a
  hardware host watchdog, fan-less option, −20…+60 °C operating target.
* Local AI: run open-weight LLMs on-device with no cloud dependency.
* Remote management of a fleet from a host PC over Ethernet (TCP/IP): monitoring, logs,
  service control, firmware + software updates, and LLM access.

## 2. Hardware partitioning

```
             ┌──────────────────────── Carrier board (common PCB, variant BOM) ─────────────────────────┐
 9–36 VDC ──►│ TVS → LM74700 ideal diode → TPS26630 eFuse → INA238 shunt ──┬─► LMR36006  3V3_SBY (MCU)   │
             │                                                             ├─► LMR36015  5V_SBY (module)  │
             │                                                             └─► LM5177 buck-boost 12V_MAIN │
             │                                                                  ├─► TPS56637 5V_MAIN      │
             │                                                                  └─► TPS56637 3V3_MAIN     │
             │  ┌─────────────────────────┐   PCIe x1 ──► i226-IT #1 ──► RJ45 "MGMT"  (eth mgmt0)         │
             │  │  COM-HPC Client module  │   PCIe x1 ──► i226-IT #2 ──► RJ45 "PLANT" (eth plant0)        │
             │  │  CPU/APU + DRAM + fTPM  │   PCIe x4 ──► M.2 M-key 2280 NVMe                              │
             │  │                         │   PCIe x1 + USB2 ──► M.2 E-key 2230 (Wi-Fi/BT, optional)       │
             │  │                         │   USB3 SS0..3 + USB2 0..3 ──► TPS2553 ×4 ──► 4× USB-A          │
             │  │                         │   USB2 #4 ──► USB2514B hub ──► touch, supervisor MCU, E-key BT │
             │  │                         │   eDP ──► (IPC-7: PTN3460 eDP→LVDS) ──► panel                  │
             │  └───────────┬─────────────┘                                                              │
             │   PWRBTN#, SYS_RESET#, SUS_S3#, SUS_S5#, VIN_PWR_OK                                       │
             │              │                                                                            │
             │  ┌───────────┴─────────────┐   8× DI  ◄── ISO1212 ×4 ◄── field 24 V                         │
             │  │ STM32G474 supervisor    │   4× DO  ──► ISO7740 ──► TPS4H160 ──► field 24 V loads          │
             │  │ Zephyr + MCUboot        │   fan PWM/tach, backlight PWM/EN, USB port EN/FAULT ×4         │
             │  │                         │   I²C: INA238, TMP1075 ×2, AT24C02 board-ID EEPROM             │
             │  └─────────────────────────┘   USB FS → hub (CDC-ACM #0 telemetry, #1 SMP DFU)              │
             └──────────────────────────────────────────────────────────────────────────────────────────────┘
```

Why a supervisor MCU: power sequencing and recovery must work even when Linux is hung.
The MCU resets the module if `ipc-iod` stops kicking the watchdog, drives outputs to a
configured safe state when the host leaves S0, and logs brown-outs and button presses.

## 3. Software on the industrial PC

| Component | Runs as | Responsibility |
|---|---|---|
| `ipc-sysmond` | user `ipc`, `Type=notify` + watchdog | Samples CPU/mem/temps/disks/net/GPU from `/proc` + `/sys` every 5 s; writes `/run/ipc/metrics.json` + SQLite `metrics`; threshold alerts → `events` + journald. |
| `ipc-iod` | user `ipc` (+`dialout`) | Owns `/dev/ipc-mcu`; parses MCU telemetry/events; kicks the MCU host watchdog; watches USB hot-plug and Ethernet carrier; writes `events` + `telemetry`; serves `/run/ipc/iod.sock`; handles power-button / power-fail shutdown. |
| `ipc-agentd` | root (needs systemctl/apt/reboot) | HTTPS REST API on `mgmt0:8443` for the host app: info, metrics, history, IO, logs, services, jobs, firmware DFU (mcumgr), signed software bundles, apt upgrade, reboot, LLM proxy + model pull. Advertises `_ipc-agent._tcp` via Avahi. |
| `ollama` | user `ollama` | Model runtime on `127.0.0.1:11434` (OpenAI-compatible `/v1`). |
| `llama-server` (optional) | user `llm` | llama.cpp server on `127.0.0.1:8080`, used for `gpt-oss-120b` GGUF with Vulkan/ROCm/CUDA offload. |
| `ipc-kiosk` (optional) | user `kiosk` | `cage` + Chromium kiosk on the local touch panel. |

Data store: `/var/lib/ipc/ipc.db` (SQLite WAL). Tables: `metrics`, `telemetry`, `events`.
Retention is enforced by `ipc-sysmond` (default 72 h metrics, 30 days events).

## 4. Networking

* `mgmt0` (port labelled MGMT) — management network, static by default
  (`192.168.250.10/24`), the only interface where 8443/22/mDNS are accepted (nftables).
* `plant0` (port labelled PLANT) — plant/OT network, DHCP, inbound closed by default.
* Interface names are pinned with systemd `.link` files by PCI path, so they never swap.

## 5. Security model

* TLS on 8443 with a per-device certificate signed by a **fleet CA** the operator owns
  (`linux/packaging/fleet-ca.sh`). The host app trusts only that CA (or an explicit
  insecure lab mode, clearly flagged in the UI).
* API auth: bearer token; only the SHA-256 of tokens is stored on the device.
* Software bundles are **Ed25519-signed**; the device holds only the public key.
* MCU firmware images are **MCUboot-signed** (ECDSA-P256); MCUboot rejects unsigned images,
  and the new image must confirm itself after a successful self-test or it is reverted.
* LLM runtimes listen on loopback only; remote access goes through the authenticated agent.

## 6. Update flows

**MCU firmware:** host uploads `zephyr.signed.bin` → agentd validates MCUboot magic, extracts
the image SHA-256/version from the TLV trailer → `mcumgr image upload` on `/dev/ipc-mcu-smp`
→ `image test <hash>` → `reset` → MCU boots the new slot, self-tests, confirms → iod sees the
new version → job succeeds.

**Software:** host uploads `bundle.tar.gz` (manifest.json + manifest.sig + payloads) → agentd
verifies signature, variant compatibility and every payload hash → installs `.deb`s / files /
scripts → restarts listed services → records `/var/lib/ipc/installed.json`.

**Models:** host asks agentd to `pull` a model → Ollama `/api/pull` progress streamed into a job.
