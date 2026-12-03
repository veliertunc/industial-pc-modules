# 1. Schematic capture in KiCad

The carrier design is written as Python (SKiDL) in `hardware/schematics/`. From that single
source we generate:

| Output | Command | Location |
|---|---|---|
| KiCad 9/10 schematic project per variant | `python kicad_export.py` | `hardware/kicad/<variant>/` |
| SKiDL netlist, grouped BOM, net report | `python ipc_carrier.py --variant <v>` | `hardware/schematics/build/` |
| Netlist + ERC cross-check | `python kicad_verify.py --variant <v>` | console |

## 1.1 What is in a generated project

```
hardware/kicad/ipc-13/
  ipc-13.kicad_pro          open this in KiCad
  ipc-13.kicad_sch          root sheet: overview + 8 hierarchical sheets
  power.kicad_sch           VIN protection, eFuse, LM5177 buck-boost, 5V/3V3 rails
  module.kicad_sch          COM-HPC Client connector
  supervisor.kicad_sch      STM32G474, INA238, TMP1075, fan, SWD
  usb.kicad_sch             USB2514B hub, 4x TPS2553 port switches, Type-A, touch
  ethernet.kicad_sch        2x i226-IT, magnetics/RJ45, LEDs
  display.kicad_sch         eDP connector / PTN3460 (IPC-7), backlight
  industrial_io.kicad_sch   ISO1212 DI, ISO7740 + TPS4H160 DO, terminal blocks
  storage.kicad_sch         M.2 M-key NVMe, AT24C02 board ID
  ipc_ipc-13.kicad_sym      generated symbols (library nickname "ipc")
  sym-lib-table             project library table
```

**How connectivity is drawn:** every pin carries a *global label* with the SKiDL net name,
so there are no wires. This is a valid KiCad schematic. ERC, netlist export, BOM and
"Update PCB from Schematic" all work. It reads like a netlist, though, not a hand-drawn
schematic. Placement puts each IC first, followed by the passives that share its nets.

**Symbols are generated boxes.** Pin *names* follow the datasheet signal names and the design
intent. Pin *numbers* are logical (1…n). They are **not** package pin numbers. Each symbol
carries `MPN`, `Footprint` and `Capture_Symbol` fields to guide replacement.

## 1.2 Regenerate after changing the design

```bash
$ cd hardware/schematics
$ python -m venv .venv && . .venv/bin/activate     # Windows: .venv\Scripts\activate
$ pip install -r requirements.txt
$ python kicad_export.py                 # all variants (or --variant ipc-13)
$ python kicad_verify.py --variant ipc-13
nets: kicad=325 skidl=325 mismatches=0
ERC warning  footprint_link_issues            x20
ERC warning  isolated_pin_label               x11
```

`kicad_verify.py` finds `kicad-cli` on `PATH`, in `KICAD_CLI`, or in the standard install
folders (pass `--kicad-cli` otherwise). It fails if any net differs from SKiDL, or on any ERC
**error**.

The expected warnings are:

* `isolated_pin_label`: intentionally unused signals, for example `eDP_TX2/3` on 2-lane
  panels, `HUB_SUSP`, `ETH*_LED_2G5`, `PG_*_SBY`. Review the list in
  `build/<v>-nets.txt` (marked `single-pin net`).
* `footprint_link_issues`: footprints that are not in KiCad's stock libraries yet (COM-HPC
  connector, I-PEX eDP, RJ45 MagJack, Phoenix MC terminal blocks, some QFN/HTSSOP packages
  whose exposed-pad size depends on the exact MPN). Create or select them during layout
  (see §1.4).

The output is deterministic: UUIDs are derived from names, so regenerating gives clean diffs.
**Do not hand-edit generated files.** Change the SKiDL source and regenerate.

## 1.3 Capture flow: from generated schematic to fab-ready design

Turning the generated schematic into a design you can send to fab is a one-time EE job per
board revision:

1. **Freeze a revision.** Run `python kicad_export.py --rev B`, copy
   `hardware/kicad/<variant>` to a new `hardware/pcb/<variant>-revB/` folder, and work only
   in that copy. From this point the copy is hand-maintained, and SKiDL stays as the review
   reference.
2. **Replace symbols** sheet by sheet. Use *Edit → Change Symbols*, pick the vendor or KiCad
   symbol named in `Capture_Symbol`, and map the pins by name. Global labels stay attached to
   the pin positions, so re-place the labels on the new pin ends.
3. **Assign real footprints** with *Tools → Assign Footprints*. Every IC's `Footprint` field
   is a starting point. Confirm each one against the MPN's package drawing, especially the
   exposed-pad and thermal-via variants.
4. **Re-run ERC.** Then compare the netlist against `build/<variant>.net` again. Use
   *File → Export → Netlist* in KiCad and compare it with `kicad_verify.py`'s parser, or
   simply diff the net report.
5. **Board checks** before layout. The checklist below must be signed off by an EE.

## 1.4 Design-review checklist (per variant)

- [ ] COM-HPC Client pinout checked against PICMG COM-HPC R1.x and the chosen module's guide
- [ ] Every IC's pin names and numbers checked against the datasheet of the exact MPN
- [ ] Power budget re-checked (see `hardware/README.md`), with inductor and eFuse ILIM set per variant
- [ ] eDP/LVDS lane count matches the panel; unused lanes terminated per the module guide
- [ ] i226-IT: strap pins, LED polarity, magnetics/MagJack centre taps, ESD on MDI
- [ ] USB: TPS2553 ILIM resistors, hub strap/EEPROM config, ESD and common-mode chokes on the connectors
- [ ] Isolated I/O: creepage/clearance across the ISO1212/ISO7740 barrier, GND_ISO separated
- [ ] Supervisor: BOOT0, NRST, SWD, HSE/HSI48 choice, USB DP pull-up handled by the MCU
- [ ] Board-ID EEPROM address and contents (`IPC-7` / `IPC-11` / `IPC-13`)
- [ ] Footprints for every `footprint_link_issues` entry created and reviewed

## 1.5 Opening in KiCad

Open `hardware/kicad/<variant>/<variant>.kicad_pro` in KiCad 9 or 10. On first save KiCad
expands the minimal project file with its defaults; that is expected. To print or share the
schematic as a PDF:

```bash
$ kicad-cli sch export pdf -o ipc-13.pdf hardware/kicad/ipc-13/ipc-13.kicad_sch
```

## Checklist

- [ ] `kicad_export.py` and `kicad_verify.py` pass for all three variants
- [ ] Revision frozen into `hardware/pcb/<variant>-rev*/` before any manual edits
- [ ] Design-review checklist (§1.4) signed off
