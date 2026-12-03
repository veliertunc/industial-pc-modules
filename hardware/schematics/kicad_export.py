#!/usr/bin/env python3
"""Export the SKiDL carrier design as a native KiCad 9/10 hierarchical schematic project.

    python kicad_export.py --variant ipc-13 [--out ../kicad]

Writes <out>/<variant>/:
    <variant>.kicad_pro         minimal project (KiCad fills in defaults on first save)
    <variant>.kicad_sch         root sheet: one hierarchical sheet per functional block
    <block>.kicad_sch           power, module, supervisor, usb, ethernet, display, industrial_io, storage
    ipc_<variant>.kicad_sym     generated symbol library (nickname "ipc")
    sym-lib-table               project library table pointing at it

Connectivity is expressed with global labels on every pin (no drawn wires), so the
KiCad netlist is identical to the SKiDL netlist; `verify` in this file checks that with
kicad-cli. Symbols are generated boxes with the same logical pin numbers as the SKiDL
netlist -- swap them for vendor symbols during capture (see hardware/README.md).

UUIDs are derived from names (uuid5), so re-running produces byte-identical files and
clean diffs. Files are generated: hand edits are overwritten on the next export.
"""
import argparse
import builtins
import math
import os
import sys
import uuid
from datetime import date

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import skidl  # noqa: E402

from blocks.display import display_block  # noqa: E402
from blocks.ethernet import ethernet_block  # noqa: E402
from blocks.industrial_io import industrial_io_block  # noqa: E402
from blocks.module import module_block  # noqa: E402
from blocks.power import power_block  # noqa: E402
from blocks.storage import storage_block  # noqa: E402
from blocks.supervisor import supervisor_block  # noqa: E402
from blocks.usb import usb_block  # noqa: E402
from variants import VARIANTS  # noqa: E402

BLOCKS = [
    ("power", "Power input, protection and rails", power_block),
    ("module", "COM-HPC Client module connector", module_block),
    ("supervisor", "STM32G474 supervisor MCU, sensors, fan", supervisor_block),
    ("usb", "4x USB 3.2 Type-A, hub, port power", usb_block),
    ("ethernet", "2x 2.5GbE Intel i226-IT", ethernet_block),
    ("display", "Panel, backlight, touch", display_block),
    ("industrial_io", "8x isolated DI, 4x isolated DO", industrial_io_block),
    ("storage", "M.2 NVMe, board-ID EEPROM", storage_block),
]

LIB = "ipc"
GRID = 2.54
PIN_LEN = 2.54
CHAR_W = 1.05  # approx. width of one 1.27 mm KiCad stroke-font character
PASSIVES = {"R", "C", "L", "D", "FB"}
NS = uuid.UUID("6f1c3c64-9d0e-4c55-9e8f-1b7f3c5a2d10")


def _circuit():
    return getattr(skidl, "default_circuit", None) or getattr(builtins, "default_circuit")


# ----------------------------------------------------------------------------- s-expressions
class Q(str):
    """A string that is always emitted quoted."""


def q(s):
    return Q(s)


def _atom(x):
    if isinstance(x, Q):
        return '"' + str(x).replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n") + '"'
    if isinstance(x, float):
        s = f"{x:.4f}".rstrip("0").rstrip(".")
        return "0" if s in ("-0", "") else s
    return str(x)


def dump(node, ind=0):
    """Serialise nested lists in KiCad's tab-indented style."""
    if not isinstance(node, list):
        return _atom(node)
    head, rest = node[0], node[1:]
    if all(not isinstance(r, list) for r in rest):
        return "\t" * ind + "(" + " ".join(_atom(x) for x in [head, *rest]) + ")"
    out = "\t" * ind + "(" + _atom(head)
    for r in rest:
        out += ("\n" + dump(r, ind + 1)) if isinstance(r, list) else (" " + _atom(r))
    return out + "\n" + "\t" * ind + ")"


def uid(*parts):
    return q(str(uuid.uuid5(NS, "/".join(map(str, parts)))))


def font(size=1.27, justify=None, hide=False, bold=False):
    f = ["font", ["size", size, size]]
    if bold:
        f.append(["bold", "yes"])
    e = ["effects", f]
    if justify:
        e.append(["justify", *justify.split()])
    if hide:
        e.append(["hide", "yes"])
    return e


def prop(name, value, x, y, angle=0, hide=False, justify=None):
    return ["property", q(name), q(value), ["at", float(x), float(y), angle], font(justify=justify, hide=hide)]


def snap(v, g=1.27):
    return round(v / g) * g


# ----------------------------------------------------------------------------- symbols
class Sym:
    """A generated library symbol. Pin positions are in symbol coordinates (y up)."""

    def __init__(self, name, kind, pin_names, desc=""):
        self.name, self.kind, self.desc = name, kind, desc
        self.pins = []  # (number, name, x, y, angle)
        if kind in PASSIVES:
            self.pins = [("1", pin_names[0], -3.81, 0.0, 0), ("2", pin_names[1], 3.81, 0.0, 180)]
            self.w2, self.top, self.bot = 2.54, 1.27, -1.27
            return
        n = len(pin_names)
        left = math.ceil(n / 2)
        lnames, rnames = pin_names[:left], pin_names[left:]
        longest = max(len(p) for p in pin_names)
        both = max((len(a) + len(b) for a, b in zip(lnames, rnames)), default=longest)
        inner = max(longest * CHAR_W + 3, both * CHAR_W + 4, 10.16)
        self.w2 = math.ceil(inner / 2 / GRID) * GRID
        rows = max(left, n - left)
        self.top = snap((rows - 1) * GRID / 2)
        for i, p in enumerate(lnames):
            self.pins.append((str(i + 1), p, -self.w2 - PIN_LEN, self.top - i * GRID, 0))
        for j, p in enumerate(rnames):
            self.pins.append((str(left + j + 1), p, self.w2 + PIN_LEN, self.top - j * GRID, 180))
        self.bot = self.top - (rows - 1) * GRID

    # body rectangle extents (y up)
    def box(self):
        if self.kind in PASSIVES:
            return -2.54, 1.016, 2.54, -1.016
        return -self.w2, self.top + 2.54, self.w2, self.bot - 2.54

    def graphics(self):
        stroke = ["stroke", ["width", 0.254], ["type", "default"]]
        k = self.kind
        if k in ("R", "FB"):
            fill = "outline" if k == "FB" else "none"
            return [["rectangle", ["start", -2.54, -1.016], ["end", 2.54, 1.016], stroke, ["fill", ["type", fill]]]]
        if k == "C":
            return [
                ["polyline", ["pts", ["xy", -0.762, -1.524], ["xy", -0.762, 1.524]], stroke, ["fill", ["type", "none"]]],
                ["polyline", ["pts", ["xy", 0.762, -1.524], ["xy", 0.762, 1.524]], stroke, ["fill", ["type", "none"]]],
                ["polyline", ["pts", ["xy", -2.54, 0.0], ["xy", -0.762, 0.0]], stroke, ["fill", ["type", "none"]]],
                ["polyline", ["pts", ["xy", 0.762, 0.0], ["xy", 2.54, 0.0]], stroke, ["fill", ["type", "none"]]],
            ]
        if k == "L":
            return [["arc", ["start", -2.54 + i * 1.27, 0.0], ["mid", -1.905 + i * 1.27, 0.635],
                     ["end", -1.27 + i * 1.27, 0.0], stroke, ["fill", ["type", "none"]]] for i in range(4)]
        if k == "D":  # anode = pin 1 (left), cathode = pin 2 (right)
            return [
                ["polyline", ["pts", ["xy", -1.27, 1.27], ["xy", -1.27, -1.27], ["xy", 1.27, 0.0], ["xy", -1.27, 1.27]],
                 stroke, ["fill", ["type", "none"]]],
                ["polyline", ["pts", ["xy", 1.27, 1.27], ["xy", 1.27, -1.27]], stroke, ["fill", ["type", "none"]]],
                ["polyline", ["pts", ["xy", -2.54, 0.0], ["xy", 2.54, 0.0]], stroke, ["fill", ["type", "none"]]],
            ]
        x0, y0, x1, y1 = self.box()
        return [["rectangle", ["start", x0, y0], ["end", x1, y1], stroke, ["fill", ["type", "background"]]]]

    def lib_node(self, prefixed):
        passive = self.kind in PASSIVES
        name = f"{LIB}:{self.name}" if prefixed else self.name
        x0, y0, x1, y1 = self.box()
        node = [
            "symbol", q(name),
            ["pin_numbers", ["hide", "yes"]] if passive else ["pin_numbers", ["hide", "no"]],
            ["pin_names", ["offset", 0.508 if not passive else 0], *([["hide", "yes"]] if passive else [])],
            ["exclude_from_sim", "no"], ["in_bom", "yes"], ["on_board", "yes"],
            prop("Reference", self.kind if passive else "U", x0, y0 + 1.27, justify="left bottom"),
            prop("Value", self.name, x0, y1 - 1.27, justify="left top"),
            prop("Footprint", "", 0, 0, hide=True),
            prop("Datasheet", "", 0, 0, hide=True),
            prop("Description", self.desc, 0, 0, hide=True),
            ["symbol", q(f"{self.name}_0_1"), *self.graphics()],
            ["symbol", q(f"{self.name}_1_1"), *[
                ["pin", "passive", "line", ["at", float(x), float(y), a], ["length", PIN_LEN if not passive else 1.27],
                 ["name", q(n), font()], ["number", q(num), font()]]
                for num, n, x, y, a in self.pins]],
        ]
        node.append(["embedded_fonts", "no"])
        return node


def sym_key(part):
    kind = part.ref_prefix if part.ref_prefix in PASSIVES and len(part.pins) == 2 else "IC"
    return kind, part.name, tuple(p.name for p in part.pins)


class SymbolTable:
    def __init__(self):
        self.by_key, self.names = {}, set()

    def get(self, part):
        key = sym_key(part)
        if key not in self.by_key:
            kind, name, pins = key
            base = {"R": "R", "C": "C", "L": "L", "D": "D", "FB": "FB"}.get(kind, name)
            base = "".join(ch if ch.isalnum() or ch in "_-+." else "_" for ch in base)
            nm, i = base, 2
            while nm in self.names:
                nm, i = f"{base}_{i}", i + 1
            self.names.add(nm)
            self.by_key[key] = Sym(nm, kind if kind in PASSIVES else "IC", list(pins),
                                   getattr(part, "description", "") or "")
        return self.by_key[key]


# ----------------------------------------------------------------------------- placement
PAPERS = [("A3", 420, 297), ("A2", 594, 420), ("A1", 841, 594), ("A0", 1189, 841)]
MARGIN, TITLE_H = 15.24, 40.64


def label_len(net):
    return len(net) * CHAR_W + 3.5


def footprint_extent(part, sym):
    """Space a placed part needs: (left, right, up, down) from its origin in sheet coords."""
    lw = max((label_len(pin.net.name) for pin, (_, _, x, _, _) in zip(part.pins, sym.pins) if x < 0), default=0)
    rw = max((label_len(pin.net.name) for pin, (_, _, x, _, _) in zip(part.pins, sym.pins) if x > 0), default=0)
    x0, y0, x1, y1 = sym.box()
    return -x0 + PIN_LEN + lw, x1 + PIN_LEN + rw, y0 + 3.81, -y1 + 3.81


def order_parts(parts):
    """ICs first, each followed by the small parts that share a non-power net with it."""
    power = {"GND", "GND_ISO", "PGND"}
    ics = [p for p in parts if sym_key(p)[0] == "IC"]
    small = [p for p in parts if sym_key(p)[0] != "IC"]
    placed, out = set(), []
    for ic_ in sorted(ics, key=lambda p: -len(p.pins)):
        out.append(ic_)
        nets = {pin.net.name for pin in ic_.pins if pin.net} - power
        for s in small:
            if s.ref not in placed and {pin.net.name for pin in s.pins if pin.net} & nets:
                placed.add(s.ref)
                out.append(s)
    out += [s for s in small if s.ref not in placed]
    return out


def pack(items, width):
    """Shelf packing. items: [(part, sym, (l, r, u, d))]. Returns placements and used height."""
    x, y, shelf_h, out = 0.0, 0.0, 0.0, []
    for part, sym, (l, r, u, d) in items:
        w, h = l + r + GRID, u + d + GRID
        if x > 0 and x + w > width:
            x, y, shelf_h = 0.0, y + shelf_h, 0.0
        out.append((part, sym, snap(x + l, GRID), snap(y + u, GRID)))
        x += w
        shelf_h = max(shelf_h, h)
    return out, y + shelf_h


def layout(items):
    for paper, pw, ph in PAPERS:
        placed, used_h = pack(items, pw - 2 * MARGIN)
        if used_h <= ph - 2 * MARGIN - TITLE_H:
            return paper, placed
    return PAPERS[-1][0], pack(items, PAPERS[-1][1] - 2 * MARGIN)[0]


# ----------------------------------------------------------------------------- schematic files
def title_block(v, sheet_title, rev):
    return ["title_block", ["title", q(f"{v['board_id']} carrier - {sheet_title}")], ["date", q(date.today().isoformat())],
            ["rev", q(rev)], ["company", q("IPC Modules reference design")],
            ["comment", 1, q(f"{v['board_id']}: {v['panel']}, VIN {v['vin_range']}")],
            ["comment", 2, q("Generated from SKiDL by kicad_export.py - do not hand-edit")],
            ["comment", 3, q("Logical pin numbers - capture with vendor symbols")]]


def sub_sheet(project, v, root_uuid, sheet_uuid, block, title, parts, symtab, rev):
    items = []
    for p in order_parts(parts):
        s = symtab.get(p)
        items.append((p, s, footprint_extent(p, s)))
    paper, placed = layout(items)
    used = {}
    body = []
    for part, sym, ox, oy in placed:
        X, Y = ox + MARGIN, oy + MARGIN
        used[sym.name] = sym
        x0, y0, x1, y1 = sym.box()
        props = [
            prop("Reference", part.ref, X + x0, Y - y0 - 1.27, justify="left bottom"),
            prop("Value", str(part.value), X + x0, Y - y1 + 1.27, justify="left top"),
            prop("Footprint", str(part.footprint or ""), X, Y, hide=True),
            prop("Datasheet", "", X, Y, hide=True),
            prop("Description", getattr(part, "description", "") or "", X, Y, hide=True),
        ]
        mpn = getattr(part, "MPN", "")
        if mpn:
            props.append(prop("MPN", mpn, X, Y, hide=True))
        ksym = getattr(part, "kicad_sym", "")
        if ksym:
            props.append(prop("Capture_Symbol", ksym, X, Y, hide=True))
        su = uid(project, block, "sym", part.ref)
        body.append(["symbol", ["lib_id", q(f"{LIB}:{sym.name}")], ["at", float(X), float(Y), 0], ["unit", 1],
                     ["exclude_from_sim", "no"], ["in_bom", "yes"], ["on_board", "yes"], ["dnp", "no"],
                     ["uuid", su], *props,
                     *[["pin", q(num), ["uuid", uid(project, block, part.ref, "pin", num)]] for num, *_ in sym.pins],
                     ["instances", ["project", q(project), ["path", q(f"/{root_uuid}/{sheet_uuid}"),
                                                          ["reference", q(part.ref)], ["unit", 1]]]]])
        for pin, (num, _, px, py, _) in zip(part.pins, sym.pins):
            net = pin.net.name
            lx, ly = X + px, Y - py
            angle, just = (180, "right") if px < 0 else (0, "left")
            body.append(["global_label", q(net), ["shape", "passive"], ["at", float(lx), float(ly), angle],
                         ["fields_autoplaced", "yes"], font(justify=just),
                         ["uuid", uid(project, block, part.ref, "lbl", num)],
                         ["property", q("Intersheetrefs"), q("${INTERSHEET_REFS}"), ["at", float(lx), float(ly), 0],
                          font(justify=just, hide=True)]])
    doc = ["kicad_sch", ["version", 20250610], ["generator", q("ipc_kicad_export")], ["generator_version", q("1.0")],
           ["uuid", q(sheet_uuid)], ["paper", q(paper)], title_block(v, title, rev),
           ["lib_symbols", *[s.lib_node(True) for s in sorted(used.values(), key=lambda s: s.name)]],
           *body, ["embedded_fonts", "no"]]
    return doc, paper


def root_sheet(project, v, root_uuid, sheets, rev):
    body, x, y = [], 25.4, 50.8
    for i, (block, title, sheet_uuid, fname, nparts) in enumerate(sheets):
        col, row = i % 4, i // 4
        sx, sy = x + col * 96.52, y + row * 50.8
        body.append(["sheet", ["at", sx, sy], ["size", 76.2, 30.48], ["exclude_from_sim", "no"], ["in_bom", "yes"],
                     ["on_board", "yes"], ["dnp", "no"], ["fields_autoplaced", "yes"],
                     ["stroke", ["width", 0.1524], ["type", "solid"]], ["fill", ["color", 0, 0, 0, 0.0]],
                     ["uuid", q(sheet_uuid)],
                     ["property", q("Sheetname"), q(block), ["at", sx, round(sy - 0.7116, 4), 0],
                      font(justify="left bottom", bold=True)],
                     ["property", q("Sheetfile"), q(fname), ["at", sx, round(sy + 31.0916, 4), 0],
                      font(justify="left top")],
                     ["instances", ["project", q(project), ["path", q(f"/{root_uuid}"), ["page", q(str(i + 2))]]]]])
        body.append(["text", q(f"{title}\n{nparts} parts"), ["exclude_from_sim", "no"], ["at", sx + 2.54, sy + 10.16, 0],
                     font(justify="left"), ["uuid", uid(project, "root", "txt", block)]])
    notes = (f"{v['title']}\n"
             f"Display: {v['panel']}   Module: {v['module']}   VIN: {v['vin_range']}\n"
             "Every variant: 4x USB 3.2 Type-A, 2x 2.5GbE (i226-IT), 8 DI / 4 DO isolated, STM32G474 supervisor.\n"
             "Connectivity uses global labels (net name = SKiDL net name). See hardware/README.md for the capture flow.")
    body.append(["text", q(notes), ["exclude_from_sim", "no"], ["at", 25.4, 22.86, 0], font(justify="left"),
                 ["uuid", uid(project, "root", "notes")]])
    return ["kicad_sch", ["version", 20250610], ["generator", q("ipc_kicad_export")], ["generator_version", q("1.0")],
            ["uuid", q(root_uuid)], ["paper", q("A3")], title_block(v, "Overview", rev), ["lib_symbols"], *body,
            ["sheet_instances", ["path", q("/"), ["page", q("1")]]], ["embedded_fonts", "no"]]


def export(variant, out, symtab, rev="A"):
    v = VARIANTS[variant]
    groups = []
    for block, title, fn in BLOCKS:
        before = set(id(p) for p in _circuit().parts)
        fn(v)
        groups.append((block, title, [p for p in _circuit().parts if id(p) not in before]))
    # SKiDL assigns final references lazily; force them now.
    for p in _circuit().parts:
        _ = p.ref

    project = variant
    d = os.path.join(out, variant)
    os.makedirs(d, exist_ok=True)
    root_uuid = str(uid(project, "root"))
    sheets = []
    for block, title, parts in groups:
        sheet_uuid = str(uid(project, "sheet", block))
        fname = f"{block}.kicad_sch"
        doc, paper = sub_sheet(project, v, root_uuid, sheet_uuid, block, title, parts, symtab, rev)
        with open(os.path.join(d, fname), "w", encoding="utf-8", newline="\n") as f:
            f.write(dump(doc) + "\n")
        sheets.append((block, title, sheet_uuid, fname, len(parts)))
        print(f"  {fname:26s} {len(parts):4d} parts  {paper}")
    with open(os.path.join(d, f"{variant}.kicad_sch"), "w", encoding="utf-8", newline="\n") as f:
        f.write(dump(root_sheet(project, v, root_uuid, sheets, rev)) + "\n")
    with open(os.path.join(d, f"{variant}.kicad_pro"), "w", encoding="utf-8", newline="\n") as f:
        f.write('{\n  "meta": {\n    "filename": "%s.kicad_pro",\n    "version": 3\n  },\n'
                '  "schematic": {\n    "legacy_lib_dir": "",\n    "legacy_lib_list": []\n  },\n'
                '  "sheets": [\n    [\n      "%s",\n      "Root"\n    ]\n  ]\n}\n' % (variant, root_uuid))
    with open(os.path.join(d, "sym-lib-table"), "w", encoding="utf-8", newline="\n") as f:
        f.write('(sym_lib_table\n\t(version 7)\n\t(lib (name "ipc")(type "KiCad")'
                f'(uri "${{KIPRJMOD}}/ipc_{variant}.kicad_sym")(options "")(descr "Generated IPC carrier symbols"))\n)\n')
    lib = ["kicad_symbol_lib", ["version", 20241209], ["generator", q("ipc_kicad_export")],
           ["generator_version", q("1.0")],
           *[s.lib_node(False) for s in sorted(symtab.by_key.values(), key=lambda s: s.name)]]
    with open(os.path.join(d, f"ipc_{variant}.kicad_sym"), "w", encoding="utf-8", newline="\n") as f:
        f.write(dump(lib) + "\n")
    return len(_circuit().parts)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--variant", choices=sorted(VARIANTS) + ["all"], default="all")
    ap.add_argument("--out", default=os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "kicad"))
    ap.add_argument("--rev", default="A")
    a = ap.parse_args()
    out = os.path.normpath(a.out)
    symtab = SymbolTable()
    names = sorted(VARIANTS) if a.variant == "all" else [a.variant]
    if len(names) > 1:
        # SKiDL keeps one global circuit per process: run each variant in a child process.
        import subprocess
        for n in names:
            subprocess.run([sys.executable, __file__, "--variant", n, "--out", out, "--rev", a.rev], check=True)
        return
    print(f"{VARIANTS[names[0]]['title']}:")
    n = export(names[0], out, symtab, a.rev)
    print(f"  {n} parts -> {os.path.join(out, names[0])}")


if __name__ == "__main__":
    main()
