"""Part factories and the shared net registry.

All parts are created with tool=SKIDL so the generator runs without KiCad libraries installed.
Each IC carries an `MPN` and the KiCad symbol to use during capture (`kicad_sym`).
Pin numbers are logical (1..n in the order given); pin names are the design intent.
"""
from skidl import SKIDL, Net, Part, Pin

_nets: dict[str, Net] = {}


def N(name: str) -> Net:
    """Return the global net called `name`, creating it on first use."""
    if name not in _nets:
        _nets[name] = Net(name)
    return _nets[name]


def ic(name, pins, footprint, mpn=None, kicad_sym="", desc="", prefix="U", value=None):
    part = Part(
        tool=SKIDL,
        name=name,
        ref_prefix=prefix,
        footprint=footprint,
        value=value or name,
        description=desc,
        pins=[Pin(num=str(i + 1), name=p) for i, p in enumerate(pins)],
    )
    part.MPN = mpn or name
    part.kicad_sym = kicad_sym
    return part


def connect(part, mapping: dict):
    """mapping: {pin_name: net_name_or_Net}."""
    for pin, net in mapping.items():
        (N(net) if isinstance(net, str) else net).__iadd__(part[pin])


def _two_pin(prefix, value, a, b, footprint, mpn=None):
    p = Part(
        tool=SKIDL,
        name=prefix,
        ref_prefix=prefix,
        footprint=footprint,
        value=value,
        pins=[Pin(num="1", name="1"), Pin(num="2", name="2")],
    )
    if mpn:
        p.MPN = mpn
    _net(a).__iadd__(p["1"])
    _net(b).__iadd__(p["2"])
    return p


def _net(x):
    return N(x) if isinstance(x, str) else x


def R(value, a, b, fp="Resistor_SMD:R_0402_1005Metric"):
    return _two_pin("R", value, a, b, fp)


def C(value, a, b="GND", fp="Capacitor_SMD:C_0402_1005Metric"):
    return _two_pin("C", value, a, b, fp)


def L(value, a, b, fp="Inductor_SMD:L_Bourns_SRP1245A", mpn=None):
    return _two_pin("L", value, a, b, fp, mpn)


def D(value, a, k, fp="Diode_SMD:D_SMA", mpn=None):
    """Diode: anode a, cathode k."""
    return _two_pin("D", value, a, k, fp, mpn)


def FB(value, a, b):
    return _two_pin("FB", value, a, b, "Inductor_SMD:L_0603_1608Metric")


def decouple(net, *values, gnd="GND"):
    for v in values:
        fp = "Capacitor_SMD:C_0805_2012Metric" if v.endswith("u") and float(v[:-1]) >= 10 else \
             "Capacitor_SMD:C_0402_1005Metric"
        C(v + "F", net, gnd, fp)


def pullup(net, rail="3V3_SBY", value="10k"):
    R(value, net, rail)


def nmos(name, g, d, s, mpn="2N7002", fp="Package_TO_SOT_SMD:SOT-23"):
    q = ic(name, ["G", "S", "D"], fp, mpn=mpn, prefix="Q")
    connect(q, {"G": g, "D": d, "S": s})
    return q
