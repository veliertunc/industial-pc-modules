#!/usr/bin/env python3
"""Generate the IPC carrier netlist + BOM for one variant.

    python ipc_carrier.py --variant ipc-13 [--out build]

Outputs:  <out>/<variant>.net        KiCad netlist (import into Pcbnew after symbol capture)
          <out>/<variant>-bom.csv    grouped BOM (value, MPN, footprint, refs)
          <out>/<variant>-nets.txt   human-readable net -> pins report for review
"""
import argparse
import csv
import os
import sys
from collections import defaultdict

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import builtins  # noqa: E402

import skidl  # noqa: E402
from skidl import generate_netlist  # noqa: E402

from blocks.display import display_block  # noqa: E402
from blocks.ethernet import ethernet_block  # noqa: E402
from blocks.industrial_io import industrial_io_block  # noqa: E402
from blocks.module import module_block  # noqa: E402
from blocks.power import power_block  # noqa: E402
from blocks.storage import storage_block  # noqa: E402
from blocks.supervisor import supervisor_block  # noqa: E402
from blocks.usb import usb_block  # noqa: E402
from variants import VARIANTS  # noqa: E402


def _circuit():
    """SKiDL < 2 exports default_circuit from the package; newer versions put it in builtins."""
    return getattr(skidl, "default_circuit", None) or getattr(builtins, "default_circuit")


def build(variant: str):
    v = VARIANTS[variant]
    power_block(v)
    module_block(v)
    supervisor_block(v)
    usb_block(v)
    ethernet_block(v)
    display_block(v)
    industrial_io_block(v)
    storage_block(v)
    return v


def write_bom(path):
    groups = defaultdict(list)
    for p in _circuit().parts:
        key = (p.name, str(getattr(p, "value", "")), getattr(p, "MPN", ""), str(getattr(p, "footprint", "")))
        groups[key].append(p.ref)
    with open(path, "w", newline="") as f:
        w = csv.writer(f)
        w.writerow(["Qty", "Part", "Value", "MPN", "Footprint", "Refs"])
        for (name, value, mpn, fp), refs in sorted(groups.items()):
            w.writerow([len(refs), name, value, mpn, fp, " ".join(sorted(refs))])


def write_net_report(path):
    with open(path, "w") as f:
        for net in sorted(_circuit().nets, key=lambda n: n.name):
            pins = [f"{p.part.ref}.{p.name}" for p in net.pins]
            if pins:
                f.write(f"{net.name}: {', '.join(pins)}\n")
            if len(pins) == 1 and not net.name.startswith("N$"):
                f.write(f"  ^ WARNING single-pin net\n")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--variant", choices=sorted(VARIANTS), required=True)
    ap.add_argument("--out", default=os.path.join(os.path.dirname(__file__), "build"))
    a = ap.parse_args()
    os.makedirs(a.out, exist_ok=True)
    v = build(a.variant)
    generate_netlist(file_=os.path.join(a.out, f"{a.variant}.net"))
    write_bom(os.path.join(a.out, f"{a.variant}-bom.csv"))
    write_net_report(os.path.join(a.out, f"{a.variant}-nets.txt"))
    print(f"{v['title']}: {len(_circuit().parts)} parts, {len(_circuit().nets)} nets -> {a.out}")


if __name__ == "__main__":
    main()
