"""COM-HPC Client module connector (J1/J2 combined, carrier-used signals only).

Signal names follow the carrier's naming; map each to the PICMG COM.HPC Client pin list
(e.g. PCIe lane numbering, USB port numbering, eDP on DDI0) of the selected module.
"""
from .parts import N, connect, ic

PCIE_LANES = {  # carrier function -> module PCIe lane(s)
    "ETH1": [0],
    "ETH2": [1],
    "WIFI": [2],
    "NVME": [4, 5, 6, 7],
}


def module_block(v):
    pins = ["VIN_PWR", "VCC_5V_SBY", "VCC_RTC", "GND",
            "PWRBTN#", "SYS_RESET#", "SUS_S3#", "SUS_S5#", "PWR_OK", "CARRIER_STBY#", "WAKE0#",
            "SMB_CLK", "SMB_DAT", "SMB_ALERT#",
            "eDP_VDD_EN", "eDP_BKLT_EN", "eDP_BKLT_CTRL", "eDP_HPD", "eDP_AUX_P", "eDP_AUX_N"]
    pins += [f"eDP_TX{i}_{p}" for i in range(4) for p in ("P", "N")]
    for i in range(5):  # USB2 0..3 external, 4 -> internal hub
        pins += [f"USB{i}_P", f"USB{i}_N"]
    for i in range(4):
        pins += [f"USB_SS{i}_TX_P", f"USB_SS{i}_TX_N", f"USB_SS{i}_RX_P", f"USB_SS{i}_RX_N"]
    pins += ["USB_OC0#", "USB_OC1#"]
    for lane in (0, 1, 2, 4, 5, 6, 7):
        pins += [f"PCIE{lane}_TX_P", f"PCIE{lane}_TX_N", f"PCIE{lane}_RX_P", f"PCIE{lane}_RX_N"]
    for clk in range(4):
        pins += [f"PCIE_REFCLK{clk}_P", f"PCIE_REFCLK{clk}_N", f"PCIE_CLKREQ{clk}#"]
    pins += ["PERST#", "PCIE_WAKE#", "THERMTRIP#"]

    m = ic("COMHPC_CLIENT", pins, "Connector_Samtec:COM-HPC_ADM6-60-01.5-L-4-2-A (x2)",
           mpn="Samtec ADM6-60-01.5-L-4-2-A x2", prefix="J",
           desc="COM-HPC Client module connector pair (J1+J2), 5 mm stack")
    m.hint = v["module"]

    m["VIN_PWR"] += N("12V_MAIN")
    m["VCC_5V_SBY"] += N("5V_SBY")
    m["GND"] += N("GND")
    m["VCC_RTC"] += N("VCC_RTC")
    connect(m, {
        "PWRBTN#": "MOD_PWRBTN#", "SYS_RESET#": "MOD_SYS_RESET#", "SUS_S3#": "MOD_SUS_S3#",
        "SUS_S5#": "MOD_SUS_S5#", "PWR_OK": "PG_12V", "CARRIER_STBY#": "MOD_CARRIER_STBY#",
        "WAKE0#": "MOD_WAKE0#", "SMB_CLK": "SMB_CLK", "SMB_DAT": "SMB_DAT", "SMB_ALERT#": "SMB_ALERT#",
        "eDP_VDD_EN": "eDP_VDD_EN", "eDP_BKLT_EN": "eDP_BKLT_EN", "eDP_BKLT_CTRL": "eDP_BKLT_PWM",
        "eDP_HPD": "eDP_HPD", "eDP_AUX_P": "eDP_AUX_P", "eDP_AUX_N": "eDP_AUX_N",
        "USB_OC0#": "USB_OC01#", "USB_OC1#": "USB_OC23#",
        "PERST#": "PCIE_PERST#", "PCIE_WAKE#": "PCIE_WAKE#", "THERMTRIP#": "MOD_THERMTRIP#",
    })
    for i in range(4):
        for p in ("P", "N"):
            m[f"eDP_TX{i}_{p}"] += N(f"eDP_TX{i}_{p}")
    for i in range(5):
        for p in ("P", "N"):
            m[f"USB{i}_{p}"] += N(f"USB{i}_{p}")
    for i in range(4):
        for s in ("TX", "RX"):
            for p in ("P", "N"):
                # module-side SS TX AC caps are on the module; RX AC caps on the device side
                m[f"USB_SS{i}_{s}_{p}"] += N(f"USB_SS{i}_{s}_{p}")
    for lane in (0, 1, 2, 4, 5, 6, 7):
        for s in ("TX", "RX"):
            for p in ("P", "N"):
                m[f"PCIE{lane}_{s}_{p}"] += N(f"PCIE{lane}_{s}_{p}")
    for clk in range(4):
        for p in ("P", "N"):
            m[f"PCIE_REFCLK{clk}_{p}"] += N(f"PCIE_REFCLK{clk}_{p}")
        m[f"PCIE_CLKREQ{clk}#"] += N(f"PCIE_CLKREQ{clk}#")

    # RTC coin cell (CR2032 holder) via Schottky
    bt = ic("BAT_CR2032", ["P", "N"], "Battery:BatteryHolder_Keystone_3034_1x20mm", mpn="Keystone 3034", prefix="BT")
    connect(bt, {"P": "VBAT_RAW", "N": "GND"})
    from .parts import D, pullup
    D("BAT54", "VBAT_RAW", "VCC_RTC", fp="Package_TO_SOT_SMD:SOT-23")

    # Module SMBus (reserved for carrier FRU/extension), sideband pull-ups
    for net, rail, val in (("SMB_CLK", "3V3_SBY", "2.2k"), ("SMB_DAT", "3V3_SBY", "2.2k"),
                           ("SMB_ALERT#", "3V3_SBY", "10k"), ("MOD_THERMTRIP#", "3V3_SBY", "10k"),
                           ("MOD_WAKE0#", "3V3_SBY", "10k"), ("MOD_CARRIER_STBY#", "3V3_SBY", "100k")):
        pullup(net, rail, val)
    return m
