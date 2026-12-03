"""2x 2.5GbE: Intel i226-IT on PCIe x1, MagJack RJ45."""
from .parts import C, N, R, connect, decouple, ic, pullup


def ethernet_block(v):
    for idx, (lane, clk, label) in enumerate(((0, 0, "MGMT"), (1, 1, "PLANT"))):
        n = idx + 1
        pfx = f"ETH{n}"
        mdi = [f"MDI{i}_{p}" for i in range(4) for p in ("P", "N")]
        u = ic("I226-IT", ["PETP", "PETN", "PERP", "PERN", "REFCLK_P", "REFCLK_N", "PE_RST_N", "CLKREQ_N",
                           "PE_WAKE_N", "XTAL_IN", "XTAL_OUT", "LED0", "LED1", "LED2", "NVM_CS", "NVM_SK",
                           "NVM_SI", "NVM_SO", "RSET", "VCC3P3", "SVR_LX", "VCC0P9", "VSS"] + mdi,
               "Package_DFN_QFN:QFN-56-1EP_7x7mm_P0.4mm", mpn="Intel I226-IT (SLNJY)",
               desc=f"2.5GbE controller, port {label}")
        connect(u, {
            # PET = controller transmit -> module RX (AC caps near i226 TX)
            "PETP": f"{pfx}_PET_P_C", "PETN": f"{pfx}_PET_N_C",
            "PERP": f"PCIE{lane}_TX_P", "PERN": f"PCIE{lane}_TX_N",
            "REFCLK_P": f"PCIE_REFCLK{clk}_P", "REFCLK_N": f"PCIE_REFCLK{clk}_N",
            "PE_RST_N": "PCIE_PERST#", "CLKREQ_N": f"PCIE_CLKREQ{clk}#", "PE_WAKE_N": "PCIE_WAKE#",
            "XTAL_IN": f"{pfx}_XI", "XTAL_OUT": f"{pfx}_XO",
            "LED0": f"{pfx}_LED_LINK", "LED1": f"{pfx}_LED_ACT", "LED2": f"{pfx}_LED_2G5",
            "NVM_CS": f"{pfx}_NVM_CS", "NVM_SK": f"{pfx}_NVM_SK", "NVM_SI": f"{pfx}_NVM_SI", "NVM_SO": f"{pfx}_NVM_SO",
            "RSET": f"{pfx}_RSET", "VCC3P3": "3V3_MAIN", "SVR_LX": f"{pfx}_SVR_LX", "VCC0P9": f"{pfx}_0V9",
            "VSS": "GND",
        })
        for i in range(4):
            for p in ("P", "N"):
                u[f"MDI{i}_{p}"] += N(f"{pfx}_MDI{i}_{p}")
        C("220nF", f"{pfx}_PET_P_C", f"PCIE{lane}_RX_P"); C("220nF", f"{pfx}_PET_N_C", f"PCIE{lane}_RX_N")
        pullup(f"PCIE_CLKREQ{clk}#", "3V3_MAIN", "10k")
        from .parts import L
        L("4.7uH", f"{pfx}_SVR_LX", f"{pfx}_0V9", fp="Inductor_SMD:L_1008_2520Metric")  # per Intel ref design
        decouple(f"{pfx}_0V9", "22u", "1u", "100n", "100n")
        decouple("3V3_MAIN", "10u", "1u", "100n", "100n", "100n")
        R("4.99k 1%", f"{pfx}_RSET", "GND")
        x = ic("XTAL_25M", ["1", "2", "GND"], "Crystal:Crystal_SMD_3225-4Pin_3.2x2.5mm", mpn="25MHz 30ppm -40..85C",
               prefix="Y")
        connect(x, {"1": f"{pfx}_XI", "2": f"{pfx}_XO", "GND": "GND"})
        C("15pF", f"{pfx}_XI"); C("15pF", f"{pfx}_XO")

        f = ic("W25Q16JV", ["CS#", "DO", "WP#", "GND", "DI", "CLK", "HOLD#", "VCC"], "Package_SO:SOIC-8_3.9x4.9mm_P1.27mm",
               mpn="W25Q16JVSSIQ", desc="i226 NVM (optional, flashless capable)")
        connect(f, {"CS#": f"{pfx}_NVM_CS", "DO": f"{pfx}_NVM_SO", "WP#": "3V3_MAIN", "GND": "GND",
                    "DI": f"{pfx}_NVM_SI", "CLK": f"{pfx}_NVM_SK", "HOLD#": "3V3_MAIN", "VCC": "3V3_MAIN"})

        tvs = ic("TVS_MDI_4L", ["L1", "L2", "L3", "L4", "L5", "L6", "L7", "L8", "GND"],
                 "Package_DFN_QFN:UDFN-10_2.5x1.0mm_P0.5mm", mpn="RClamp0524PA x2", desc="MDI ESD")
        for i, p in enumerate(mdi):
            tvs[f"L{i+1}"] += N(f"{pfx}_{p}")
        tvs["GND"] += N("GND")

        rj = ic("RJ45_MAGJACK_2G5", mdi + ["LED_G_A", "LED_G_K", "LED_Y_A", "LED_Y_K", "SHIELD"],
                "Connector_RJ:RJ45_MagJack_2.5G", mpn="2.5GBASE-T MagJack, -40..85C", prefix="J",
                desc=f"RJ45 {label}")
        for p in mdi:
            rj[p] += N(f"{pfx}_{p}")
        connect(rj, {"LED_G_A": "3V3_MAIN", "LED_G_K": f"{pfx}_LED_LINK_R", "LED_Y_A": "3V3_MAIN",
                     "LED_Y_K": f"{pfx}_LED_ACT_R", "SHIELD": "CHASSIS"})
        R("330", f"{pfx}_LED_LINK_R", f"{pfx}_LED_LINK"); R("330", f"{pfx}_LED_ACT_R", f"{pfx}_LED_ACT")
