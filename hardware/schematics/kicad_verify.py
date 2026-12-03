#!/usr/bin/env python3
"""Check a generated KiCad project against the SKiDL netlist using kicad-cli.

    python kicad_verify.py --variant ipc-13 [--kicad-cli PATH] [--kicad-dir ../kicad] [--build build]

1. kicad-cli exports the KiCad netlist and runs ERC on <kicad-dir>/<variant>/<variant>.kicad_sch.
2. ipc_carrier.py's netlist (<build>/<variant>.net) is regenerated if missing.
3. Every net is compared as a set of (reference, pin) pairs. Exit code 1 on any mismatch
   or on ERC errors; ERC warnings are printed but tolerated.
"""
import argparse
import collections
import json
import os
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
CANDIDATES = [
    r"C:\Program Files\KiCad\10.0\bin\kicad-cli.exe",
    r"D:\Program Files\KiCad\10.0\bin\kicad-cli.exe",
    r"C:\Program Files\KiCad\9.0\bin\kicad-cli.exe",
    "/Applications/KiCad/KiCad.app/Contents/MacOS/kicad-cli",
    "/usr/bin/kicad-cli",
]


def find_cli(explicit):
    for c in [explicit, os.environ.get("KICAD_CLI"), shutil.which("kicad-cli"), *CANDIDATES]:
        if c and os.path.exists(c):
            return c
    sys.exit("kicad-cli not found: pass --kicad-cli or set KICAD_CLI")


def parse_sexpr(text):
    tokens, i, n = [], 0, len(text)
    while i < n:
        c = text[i]
        if c in "()":
            tokens.append(c)
            i += 1
        elif c.isspace():
            i += 1
        elif c == '"':
            j, buf = i + 1, []
            while text[j] != '"':
                if text[j] == "\\":
                    j += 1
                buf.append(text[j])
                j += 1
            tokens.append(("s", "".join(buf)))
            i = j + 1
        else:
            j = i
            while j < n and not text[j].isspace() and text[j] not in "()":
                j += 1
            tokens.append(("s", text[i:j]))
            i = j
    stack = [[]]
    for t in tokens:
        if t == "(":
            stack.append([])
        elif t == ")":
            done = stack.pop()
            stack[-1].append(done)
        else:
            stack[-1].append(t[1])
    return stack[0][0]


def nets_of(path):
    """{net_name: frozenset((ref, pin))} from a KiCad s-expression netlist."""
    root = parse_sexpr(open(path, encoding="utf-8").read())
    out = {}
    for sec in root[1:]:
        if isinstance(sec, list) and sec and sec[0] == "nets":
            for net in sec[1:]:
                name = next(x[1] for x in net[1:] if isinstance(x, list) and x[0] == "name")
                nodes = frozenset(
                    (next(y[1] for y in x[1:] if y[0] == "ref"), next(y[1] for y in x[1:] if y[0] == "pin"))
                    for x in net[1:] if isinstance(x, list) and x[0] == "node")
                out[name.lstrip("/")] = nodes
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--variant", required=True)
    ap.add_argument("--kicad-cli")
    ap.add_argument("--kicad-dir", default=os.path.join(HERE, "..", "kicad"))
    ap.add_argument("--build", default=os.path.join(HERE, "build"))
    a = ap.parse_args()
    cli = find_cli(a.kicad_cli)
    sch = os.path.join(a.kicad_dir, a.variant, f"{a.variant}.kicad_sch")
    skidl_net = os.path.join(a.build, f"{a.variant}.net")
    if not os.path.exists(skidl_net):
        subprocess.run([sys.executable, os.path.join(HERE, "ipc_carrier.py"), "--variant", a.variant,
                        "--out", a.build], check=True, capture_output=True)
    tmp = tempfile.mkdtemp()
    k_net, erc = os.path.join(tmp, "k.net"), os.path.join(tmp, "erc.json")
    subprocess.run([cli, "sch", "export", "netlist", "--format", "kicadsexpr", "-o", k_net, sch],
                   check=True, capture_output=True)
    subprocess.run([cli, "sch", "erc", "--format", "json", "-o", erc, sch], capture_output=True)

    kn, sn = nets_of(k_net), nets_of(skidl_net)
    # Unconnected-pin pseudo nets ("unconnected-(...)") only exist on the KiCad side.
    kn = {k: v for k, v in kn.items() if not k.startswith("unconnected-") and v}
    sn = {k: v for k, v in sn.items() if v}
    bad = 0
    for name in sorted(set(kn) | set(sn)):
        if kn.get(name) != sn.get(name):
            bad += 1
            if bad <= 20:
                print(f"MISMATCH {name}: kicad={sorted(kn.get(name, []))} skidl={sorted(sn.get(name, []))}")
    print(f"nets: kicad={len(kn)} skidl={len(sn)} mismatches={bad}")

    report = json.load(open(erc, encoding="utf-8"))
    viol = [(v["severity"], v["type"], v["description"], [i["description"] for i in v.get("items", [])])
            for s in report["sheets"] for v in s["violations"]]
    counts = collections.Counter((s, t) for s, t, _, _ in viol)
    for (sev, typ), c in counts.most_common():
        print(f"ERC {sev:8s} {typ:32s} x{c}")
    errors = [v for v in viol if v[0] == "error"]
    for sev, typ, desc, items in errors[:10]:
        print(f"  {typ}: {desc} {items[:2]}")
    shutil.rmtree(tmp, ignore_errors=True)
    sys.exit(1 if bad or errors else 0)


if __name__ == "__main__":
    main()
