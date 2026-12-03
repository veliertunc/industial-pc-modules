# Hardware — IPC carrier board family

One **8-layer** carrier PCB (PCIe Gen4 / USB3 / eDP routing, 85 Ω/90 Ω/100 Ω
impedance control) with a variant-specific BOM and enclosure. The schematic is maintained as
code in [`schematics/`](schematics) using [SKiDL](https://github.com/devbisme/skidl), which
generates a KiCad netlist and a BOM per variant **and native KiCad 9/10 schematic projects**
in [`kicad/`](kicad).

```
pip install -r hardware/schematics/requirements.txt
python hardware/schematics/ipc_carrier.py --variant ipc-7   # → build/ipc-7.net, build/ipc-7-bom.csv
python hardware/schematics/kicad_export.py                   # → kicad/<variant>/<variant>.kicad_pro (all variants)
python hardware/schematics/kicad_verify.py --variant ipc-7   # KiCad netlist == SKiDL netlist, ERC errors = 0
```

## KiCad schematics

| Project | Sheets | Parts |
|---|---|---|
| [`kicad/ipc-7/ipc-7.kicad_pro`](kicad/ipc-7) | overview + power, module, supervisor, usb, ethernet, display, industrial_io, storage | 337 |
| [`kicad/ipc-11/ipc-11.kicad_pro`](kicad/ipc-11) | same | 332 |
| [`kicad/ipc-13/ipc-13.kicad_pro`](kicad/ipc-13) | same | 333 |

The projects are hierarchical (one sheet per functional block) and use global labels on
every pin for connectivity, with generated symbols (library nickname `ipc`, embedded in each
project). Verified with KiCad 10.0.6 `kicad-cli`:

* the exported netlist matches the SKiDL netlist net-for-net (0 mismatches);
* ERC reports 0 errors;
* the warnings are only intentionally unused signals and footprints that are not in the
  stock libraries.

They are **generated**: change the SKiDL blocks and re-run `kicad_export.py`. For the
capture flow (vendor symbols, footprints, freezing a revision for layout), see
[docs/guides/01-kicad-schematics.md](../docs/guides/01-kicad-schematics.md).

> **Review required.** IC pin numbers in the generated netlist are logical placeholders; pin
> names/connectivity are the design intent. Capture with vendor KiCad symbols, check every
> block against its datasheet reference design and the PICMG COM-HPC Client pinout of the
> chosen module, then run SI/PI review before fabrication.

## Variant matrix

| | IPC-7 | IPC-11 | IPC-13 AI |
|---|---|---|---|
| Panel | 7.0" 1280×800 LVDS (single ch., 6-bit/8-bit), 1000 nits | 11.6" 1920×1080 eDP 1.2 (2 lane), 800 nits | 13.3" 1920×1080 eDP 1.4 (2 lane), 800 nits |
| Panel I/F on carrier | PTN3460 eDP→LVDS bridge, DF19 20-pin | I-PEX 20455-030E 30-pin eDP | I-PEX 20455-030E 30-pin eDP |
| Touch | PCAP, USB-HID via internal hub | PCAP, USB-HID | PCAP, USB-HID, glove mode |
| Module | COM-HPC Client Size A, 15–28 W | COM-HPC Client Size B, 28–45 W | COM-HPC Client, 128 GB unified-memory APU class, 55–120 W cTDP |
| Memory | 32 GB | 64 GB | 128 GB |
| Storage | M.2 2280 NVMe 256 GB | M.2 2280 NVMe 512 GB | M.2 2280 NVMe 2 TB (models) |
| Cooling | Fanless, finned rear housing | Fanless / optional fan | Heat-pipe + 2× 60 mm PWM fans |
| DC input | 9–36 V, 60 W max | 9–36 V, 90 W max | 18–36 V, 180 W max |
| USB | 4× USB 3.2 Gen1 Type-A, 0.9 A each, per-port switched | same | same |
| Ethernet | 2× 2.5GBASE-T, Intel i226-IT, TSN capable | same | same |
| Industrial I/O | 8× DI (24 V, Type 1/3), 4× DO (24 V, 0.5 A high-side) | same | same |
| Front | Power button, status LED | same | same |
| LLM | gpt-oss:20b (CPU/iGPU), 3–8B models | gpt-oss:20b on iGPU | gpt-oss:120b on iGPU (unified memory) |

The 13" AI variant can alternatively use a Size C module with 4× SO-DIMM (up to 192 GB DDR5);
gpt-oss-120b then runs CPU-bound (MoE, ~5 B active params) at lower token rates.
Confirm module availability and the exact COM-HPC pin mapping with the module vendor.

## Power budget (worst case)

| Rail | Source | IPC-7 | IPC-11 | IPC-13 AI | Consumers |
|---|---|---|---|---|---|
| VIN_PWR 12 V | LM5177 buck-boost | 3.0 A | 5.0 A | 12.5 A | module, panel backlight |
| 5V_MAIN | TPS56637 (from 12 V) | 4.5 A | 4.5 A | 4.5 A | 4× USB (3.6 A), touch, hub |
| 3V3_MAIN | TPS56637 (from 12 V) | 4.0 A | 4.0 A | 4.0 A | NVMe (2.5 A), 2× i226, PTN3460, hub, E-key |
| 5V_SBY | LMR36015 (from VIN) | 1.0 A | 1.0 A | 1.5 A | module standby |
| 3V3_SBY | LMR36006 (from VIN) | 0.3 A | 0.3 A | 0.3 A | MCU, INA238, TMP1075, isolators |

LM5177 power stage (inductor, FETs, Cout) is sized per variant; see `variants.py`.

## Block descriptions (what the SKiDL code implements)

### Power entry (`blocks/power.py`)
3-pin pluggable terminal (V+, V−, PE) → SMCJ36A TVS → **LM74700** ideal-diode controller with
N-FET (reverse polarity, 60 V) → **TPS26630** 60 V eFuse (UV 8.5 V/OV 38 V, I_LIM per variant) →
**INA238** 5 mΩ shunt (85 V capable; MCU reads V/I) → rails as above. `RAIL12_EN` and `PG_12V`
connect to the supervisor; `VIN_PWR` to the module follows `SUS_S3#` (handled by the MCU).

### Supervisor (`blocks/supervisor.py`)
**STM32G474RET6**, USB FS (HSI48 + CRS, no crystal) to the internal hub; SWD on a TC2030 pad;
I²C1: INA238 @0x40, TMP1075 @0x48 (board) / @0x49 (air inlet), AT24C02 @0x50 (board ID).
Controls: module `PWRBTN#` and `SYS_RESET#` (open-drain), reads `SUS_S3#`/`SUS_S5#`, front
button, fan PWM (25 kHz open-drain, 5 V-tolerant pin) + tach, backlight EN/PWM (with
74LVC1G157 mux selecting module vs. MCU PWM), USB port EN/FAULT ×4, DO enables + fault, DI ×8.

### USB (`blocks/usb.py`)
Four external ports from module USB3 SS0–3 + USB2 0–3. Each port: **TPS2553** current-limited
switch (I_LIM ≈ 1.1 A, `EN` from MCU, `FAULT#` to MCU), **TPD4EUSB30** (SS pairs) +
**TPD2EUSB30** (D+/D−) ESD, 150 µF + 10 µF VBUS bulk, Type-A USB3 connector, shield to chassis
via 1 MΩ ∥ 4.7 nF. Internal **USB2514B** hub on module USB2 #4: port 1 touch, port 2 supervisor
MCU, port 3 M.2 E-key BT, port 4 service header.

### Ethernet (`blocks/ethernet.py`)
Two **Intel i226-IT** on PCIe x1 each (module PCIe lanes 0/1, 100 nF TX AC caps on carrier,
REFCLK, PERST#, CLKREQ#, WAKE#). 25 MHz crystal per PHY, 3.3 V from 3V3_MAIN, optional
W25Q16 NVM, MDI to 2.5G-rated MagJack (integrated magnetics + LEDs), 4-line TVS on MDI.
Follow Intel's i226 reference schematic for the internal SVR inductor and decoupling.

### Display (`blocks/display.py`)
IPC-7: **PTN3460** eDP→LVDS (2-lane eDP in, single-channel LVDS out), panel VDD 3.3 V via
TPS22918 load switch (module `eDP_VDD_EN`), backlight 12 V via TPS22810 (`BL_EN`), PWM mux.
IPC-11/13: direct eDP to 30-pin I-PEX connector with same power/backlight gating.

### Industrial I/O (`blocks/industrial_io.py`)
DI: 4× **ISO1212** (dual-channel, IEC 61131-2 Type 1/3, R_SENSE 562 Ω), outputs to MCU.
DO: **ISO7740** (4 forward channels) → **TPS4H160** quad 24 V high-side switch (0.5 A/ch,
current-sense/diag via **ISO7710** back to MCU). Field supply 24 V on the I/O terminal, isolated
from logic ground (2.5 kV). Two 10-pin pluggable terminals.

### Storage & expansion (`blocks/storage.py`)
M.2 M-key 2280 (PCIe x4 Gen4, 3V3_MAIN), M.2 E-key 2230 (PCIe x1 + USB2 from hub).
TPM: module fTPM (or optional SLB9672 on module SPI — DNP by default).

## Layout rules (summary)
* PCIe Gen4/USB3: 85 Ω diff, length match ±0.1 mm in pair, AC caps near TX, no stubs.
* eDP 100 Ω diff (85 Ω on some modules – match module guide); LVDS 100 Ω.
* MDI: 100 Ω pairs, keep-out under magnetics, chassis-ground split at RJ45.
* Isolation barrier ≥ 3 mm creepage on I/O section; field GND not connected to logic GND.
* Buck-boost hot loops minimized; INA238 Kelvin sense on shunt.
