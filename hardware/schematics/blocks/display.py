"""Panel interface: LVDS via PTN3460 (IPC-7) or direct eDP (IPC-11 / IPC-13)."""
from .parts import C, N, R, connect, decouple, ic, pullup


def _panel_power():
    vdd = ic("TPS22918", ["VIN", "VOUT", "ON", "QOD", "CT", "GND"], "Package_TO_SOT_SMD:SOT-23-6",
             mpn="TPS22918DBVR", desc="Panel VDD 3.3V switch")
    connect(vdd, {"VIN": "3V3_MAIN", "VOUT": "PANEL_VDD", "ON": "eDP_VDD_EN", "QOD": "PANEL_VDD",
                  "CT": "PANEL_VDD_CT", "GND": "GND"})
    C("1nF", "PANEL_VDD_CT"); decouple("PANEL_VDD", "10u", "100n")

    bl = ic("TPS22810", ["VIN", "VOUT", "EN", "QOD", "CT", "VBIAS", "GND"], "Package_TO_SOT_SMD:SOT-23-6",
            mpn="TPS22810DBVR", desc="Backlight 12V switch")
    connect(bl, {"VIN": "12V_MAIN", "VOUT": "BL_PWR", "EN": "BL_EN", "QOD": "BL_PWR", "CT": "BL_CT",
                 "VBIAS": "3V3_MAIN", "GND": "GND"})
    C("4.7nF", "BL_CT"); decouple("BL_PWR", "22u", "100n")

    # BL_EN = module eDP_BKLT_EN AND MCU BL_EN_MCU
    g = ic("74LVC1G08", ["A", "B", "Y", "VCC", "GND"], "Package_TO_SOT_SMD:SOT-353_SC-70-5", mpn="SN74LVC1G08DCKR")
    connect(g, {"A": "eDP_BKLT_EN", "B": "BL_EN_MCU", "Y": "BL_EN", "VCC": "3V3_SBY", "GND": "GND"})
    # BL_PWM = SEL ? MCU : module
    mux = ic("74LVC1G157", ["I0", "I1", "S", "E#", "Y", "VCC", "GND"], "Package_TO_SOT_SMD:SOT-363_SC-70-6",
             mpn="SN74LVC1G157DCKR")
    connect(mux, {"I0": "eDP_BKLT_PWM", "I1": "BL_PWM_MCU", "S": "BL_SEL_MCU", "E#": "GND", "Y": "BL_PWM",
                  "VCC": "3V3_SBY", "GND": "GND"})
    R("100k", "BL_EN_MCU", "3V3_SBY"); R("100k", "BL_SEL_MCU", "GND")


def display_block(v):
    _panel_power()
    lanes = v["edp_lanes"]
    if v["panel_if"] == "lvds":
        br = ic("PTN3460", ["DP_ML0_P", "DP_ML0_N", "DP_ML1_P", "DP_ML1_N", "AUX_P", "AUX_N", "HPD",
                            "LVDS_A0_P", "LVDS_A0_N", "LVDS_A1_P", "LVDS_A1_N", "LVDS_A2_P", "LVDS_A2_N",
                            "LVDS_A3_P", "LVDS_A3_N", "LVDS_ACLK_P", "LVDS_ACLK_N",
                            "PD_N", "RST_N", "CFG1", "CFG2", "CFG3", "CFG4", "VDD33", "VDD18", "GND"],
                 "Package_DFN_QFN:HVQFN-56-1EP_7x7mm_P0.4mm", mpn="PTN3460BS/F6", desc="eDP to LVDS bridge")
        connect(br, {"AUX_P": "eDP_AUX_P", "AUX_N": "eDP_AUX_N", "HPD": "eDP_HPD", "PD_N": "eDP_VDD_EN",
                     "RST_N": "PG_3V3_MAIN", "VDD33": "3V3_MAIN", "VDD18": "BR_1V8", "GND": "GND",
                     "CFG1": "GND", "CFG2": "GND", "CFG3": "3V3_MAIN", "CFG4": "GND"})
        for i in range(2):
            for p in ("P", "N"):
                C("100nF", f"eDP_TX{i}_{p}", f"BR_ML{i}_{p}")
                br[f"DP_ML{i}_{p}"] += N(f"BR_ML{i}_{p}")
        for s in ("A0", "A1", "A2", "A3", "ACLK"):
            for p in ("P", "N"):
                br[f"LVDS_{s}_{p}"] += N(f"LVDS_{s}_{p}")
        ldo = ic("TLV75518", ["IN", "EN", "OUT", "GND"], "Package_TO_SOT_SMD:SOT-23-5", mpn="TLV75518PDBVR")
        connect(ldo, {"IN": "3V3_MAIN", "EN": "3V3_MAIN", "OUT": "BR_1V8", "GND": "GND"})
        decouple("BR_1V8", "1u", "100n", "100n"); decouple("3V3_MAIN", "10u", "100n", "100n")

        con_pins = ["VDD1", "VDD2", "GND1", "GND2", "A0_N", "A0_P", "A1_N", "A1_P", "A2_N", "A2_P",
                    "CLK_N", "CLK_P", "A3_N", "A3_P", "BL_PWR1", "BL_PWR2", "BL_EN", "BL_PWM", "GND3", "GND4"]
        j = ic("LVDS_20P", con_pins, "Connector_Hirose:Hirose_DF19G-20P-1H", mpn="DF19G-20P-1H(54)", prefix="J",
               desc=f"Panel: {v['panel']}")
        m = {"VDD1": "PANEL_VDD", "VDD2": "PANEL_VDD", "BL_PWR1": "BL_PWR", "BL_PWR2": "BL_PWR", "BL_EN": "BL_EN",
             "BL_PWM": "BL_PWM", "CLK_N": "LVDS_ACLK_N", "CLK_P": "LVDS_ACLK_P"}
        for g in ("GND1", "GND2", "GND3", "GND4"):
            m[g] = "GND"
        for s in ("A0", "A1", "A2", "A3"):
            m[f"{s}_N"], m[f"{s}_P"] = f"LVDS_{s}_N", f"LVDS_{s}_P"
        connect(j, m)
    else:
        con_pins = ["VDD1", "VDD2", "GND1", "GND2", "GND3", "HPD", "AUX_P", "AUX_N", "BL_PWR1", "BL_PWR2",
                    "BL_EN", "BL_PWM", "BL_GND"] + [f"ML{i}_{p}" for i in range(lanes) for p in ("P", "N")]
        j = ic("EDP_30P", con_pins, "Connector_IPEX:IPEX_20455-030E", mpn="I-PEX 20455-030E-12", prefix="J",
               desc=f"Panel: {v['panel']}")
        m = {"VDD1": "PANEL_VDD", "VDD2": "PANEL_VDD", "GND1": "GND", "GND2": "GND", "GND3": "GND", "HPD": "eDP_HPD",
             "BL_PWR1": "BL_PWR", "BL_PWR2": "BL_PWR", "BL_EN": "BL_EN", "BL_PWM": "BL_PWM", "BL_GND": "GND"}
        connect(j, m)
        for p in ("P", "N"):  # AUX AC coupling on carrier
            C("100nF", f"eDP_AUX_{p}", f"PANEL_AUX_{p}")
            j[f"AUX_{p}"] += N(f"PANEL_AUX_{p}")
        for i in range(lanes):  # main-link AC caps typically on module; 0R footprints here
            for p in ("P", "N"):
                R("0 (or 100nF)", f"eDP_TX{i}_{p}", f"PANEL_ML{i}_{p}")
                j[f"ML{i}_{p}"] += N(f"PANEL_ML{i}_{p}")
        R("100k", "eDP_HPD", "GND")
