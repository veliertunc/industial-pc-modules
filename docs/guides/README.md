# Guides

Step-by-step procedures for building, bringing up, configuring and operating IPC-7 / IPC-11 /
IPC-13 units. The reference material (wire formats, architecture) lives one level up in
[`docs/`](..); these guides tell you **what to do, in which order, and how to check it worked**.

| # | Guide | Use it when |
|---|---|---|
| 1 | [Schematic capture in KiCad](01-kicad-schematics.md) | Opening, regenerating and turning the generated schematics into a PCB |
| 2 | [Board bring-up](02-board-bringup.md) | First power-on of a new carrier board |
| 3 | [Supervisor firmware](03-supervisor-firmware.md) | Building, signing, flashing and field-updating the STM32G474 |
| 4 | [Embedded kernel setup](04-embedded-kernel.md) | Choosing, building and installing the Linux kernel (incl. PREEMPT_RT) |
| 5 | [OS install and provisioning](05-os-provisioning.md) | Turning a blank NVMe into a managed IPC unit |
| 6 | [Device configuration](06-device-configuration.md) | Changing network, display, I/O, watchdog, services, tokens, certificates |
| 7 | [Local LLM setup](07-local-llm.md) | Installing Ollama / llama.cpp and gpt-oss models |
| 8 | [Fleet management and updates](08-fleet-and-updates.md) | Host app, signed update bundles, release flow |
| 9 | [Troubleshooting](09-troubleshooting.md) | Something does not work |

## Recommended order for a new unit

```
 hardware ─► 1 KiCad capture ─► fab ─► 2 bring-up ─► 3 flash supervisor
 software ─► 4 kernel (.deb) ─► 5 install OS + provision ─► 6 configure ─► 7 LLM ─► 8 add to fleet
```

Steps 4–8 also apply to a COM-HPC evaluation carrier while the custom board is in fab: the
daemons run without the supervisor MCU (I/O endpoints report `connected: false`).

## Conventions

* Commands prefixed with `$` run on your workstation, `#` as root on the IPC unit.
* `<variant>` is one of `ipc-7`, `ipc-11`, `ipc-13`.
* Paths like `linux/setup/provision.sh` are relative to the repository root.
* Every guide ends with a **Checklist** you can tick off per unit.
