# 2. Board bring-up

First power-on of a newly assembled carrier, **without** the COM-HPC module fitted first, then
with it. Work through the stages in order and stop at the first failure.

**Equipment:** a bench supply (0–40 V, current limit), a DMM, an oscilloscope, a thermal
camera or probe, an ST-LINK V3 with a TC2030-IDC-NL cable, a USB-C cable, and a 24 V supply
for the I/O.

## Stage 0: visual and impedance checks (unpowered)

1. Inspect the board: TVS, LM74700 FET and eFuse orientation; the buck-boost inductor and
   FETs are the variant's parts (see `hardware/schematics/variants.py`).
2. Measure each rail to GND. Expect no hard short (< 10 Ω is suspicious; large capacitor
   banks read low at first and then climb):

| Rail | Typical idle resistance to GND |
|---|---|
| VIN_PROT | > 10 kΩ |
| 12V_MAIN (VIN_PWR) | > 1 kΩ |
| 5V_MAIN, 5V_SBY | > 500 Ω |
| 3V3_MAIN, 3V3_SBY | > 200 Ω |

## Stage 1: input protection and standby rails (no module)

Set the supply to **24 V with a 0.3 A limit** and connect it to the DC terminal
(V+, V−, PE).

| Check | Expected |
|---|---|
| Input current | < 50 mA (MCU not yet flashed) |
| VIN_PROT | ≈ VIN − 50 mV (the ideal diode conducts) |
| 3V3_SBY | 3.30 V ± 2 % |
| 5V_SBY | 5.0 V ± 3 % |
| 12V_MAIN, 5V_MAIN, 3V3_MAIN | **0 V**: off until the MCU asserts `RAIL12_EN` |

Then the protection tests:

* Reverse the supply polarity: input current ≈ 0 and nothing gets warm.
* Ramp the input from 0 to 9 V: the eFuse stays off below the UV threshold (≈ 8.5 V, 18 V
  variant: see the TPS26630 divider).
* Ramp from 36 to 40 V **slowly**: the eFuse turns off at ≈ 38 V (OV).

## Stage 2: flash the supervisor MCU

Follow [guide 3](03-supervisor-firmware.md) §3.2. You need the TC2030 SWD cable and the
first-time flash (MCUboot + application).

Expected after flashing:

* The status LED blinks slowly (standby). It is solid in S0 and blinks fast on power fail
  (`src/power.c`).
* With the module absent, `SUS_S3#`/`SUS_S5#` read low and the MCU reports `pstate: "S5"`.
* The MCU enumerates over the hub only once the module is present (the hub is on
  3V3_MAIN). Until then, use the SWD RTT/UART console for logs.

## Stage 3: main rails under MCU control (no module)

The MCU drives `RAIL12_EN` from the module's **`SUS_S3#`**: the rails are on in S0 and off
in S5. With no module fitted, pull `SUS_S3#` and `SUS_S5#` high to 3V3_SBY through 10 kΩ at
their test points (or use a COM-HPC breakout) to simulate S0. You should see the rails come
up in this order: **12V_MAIN → 5V_MAIN → 3V3_MAIN**, each with a PG.

| Check | Expected |
|---|---|
| 12V_MAIN | 12.0 V ± 2 % at no load; check at 9 V and 36 V input (buck-boost range) |
| 5V_MAIN / 3V3_MAIN | ±2 % |
| Soft-start | Monotonic, no overshoot > 5 % (scope) |
| Load step | 12V_MAIN with a 0→5 A electronic load: droop < 5 %, no oscillation |

Release the pull-ups. The MCU sees S5, drops `RAIL12_EN`, and applies the `do_safe` output
mask. That confirms the sequencing path. With `auto_on=1`, the MCU then pulses `PWRBTN#`
once (it has no effect without a module).

## Stage 4: module fitted

1. Fit the COM-HPC module with its heatsink and fan (IPC-13 AI: both fans). Keep the
   current limit at 3 A for the first boot.
2. Press the button. The module's `SUS_S5#` and `SUS_S3#` go high, the MCU enables
   `VIN_PWR`, and the BIOS POSTs on the panel. If the panel is not ready yet, use the
   module's DP-over-USB-C or debug header.
3. In the BIOS setup:
   * enable the PCIe ports for lanes 0/1 (i226) and the x4 port (NVMe);
   * set the eDP panel timing if the module asks for it;
   * IPC-13 AI: set the **UMA frame buffer to the minimum** (512 MB) so that GTT can use
     the rest of RAM ([guide 7](07-local-llm.md));
   * enable the hardware watchdog (iTCO/SP5100) if the BIOS offers it;
   * enable Secure Boot only after the kernel signing flow in [guide 4](04-embedded-kernel.md)
     is set up.

## Stage 5: interface checks from Linux

Boot any recent Linux live image, or the provisioned image from [guide 5](05-os-provisioning.md):

```bash
# lspci -nn | grep -Ei 'ethernet|non-volatile'   # 2x 8086:125c (i226), 1x NVMe
# ip -br link                                     # two igc interfaces (mgmt0/plant0 once provisioned)
# ethtool <if> | grep -E 'Speed|Link'             # 2500Mb/s with a 2.5G peer
# lsusb -t                                        # hub 0424:2514 with MCU (1209:5050) and touch below it
# ls -l /dev/ipc-mcu /dev/ipc-mcu-smp             # udev symlinks (after provisioning)
# i2cdetect -l; sensors                           # SMBus present, module temps visible
# cat /sys/class/drm/card*-eDP-1/status           # connected
```

Check each USB port: plug in a USB 3 stick and confirm 5 Gb/s (`lsusb -t` shows
`5000M`). Then short the port's VBUS through a 2 Ω load: the TPS2553 limits the current,
`FAULT#` reaches the MCU, and the event shows up:

```bash
# journalctl -u ipc-iod -f      # expect: usb_fault port=N, then retry/latch-off
```

Check the isolated I/O: connect 24 V field power to the I/O terminal and toggle each input
with a switch to 24 V. Drive each output from the host app (**I/O & Power** tab), or from the
unit itself:

```bash
# curl -sk -H "Authorization: Bearer $TOKEN" -d '{"ch":0,"value":true}' \
       -H 'Content-Type: application/json' https://127.0.0.1:8443/api/v1/io/do
```

Measure isolation: apply 500 V DC between field GND and chassis GND and check that the
insulation resistance is > 100 MΩ. The production hipot test belongs to the manufacturing
test plan, not to bring-up.

## Stage 6: thermal and power soak

Run a 2-hour soak at maximum ambient (or in a thermal chamber) with
`stress-ng --cpu 0 --vm 2` plus a GPU load. IPC-13 AI: run gpt-oss-120b inference in a loop
([guide 7](07-local-llm.md) §7.5).

| Check | Limit |
|---|---|
| `t_board_dc` from the MCU | < 85 °C (850) |
| Buck-boost FETs and inductor | < 105 °C (thermal camera) |
| Throttling | None in `journalctl -k` (or record the sustained clocks) |
| VIN dip at 9 V input (IPC-7/11) or 18 V (IPC-13) | No brown-out reset |

## Checklist

- [ ] Stage 0–1: rails, reverse polarity, UV/OV
- [ ] Stage 2: MCU flashed, heartbeat
- [ ] Stage 3: sequencing, load step
- [ ] Stage 4: module POST, BIOS settings recorded
- [ ] Stage 5: 2× 2.5GbE, NVMe Gen4, 4× USB 3 + fault, touch, panel, DI ×8, DO ×4, isolation
- [ ] Stage 6: thermal soak passed; results filed with the board serial
