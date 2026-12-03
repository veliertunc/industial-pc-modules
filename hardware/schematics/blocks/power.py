"""Power entry and rail generation."""
from .parts import C, D, L, N, R, connect, decouple, ic, nmos


def power_block(v):
    # ---- Input connector + protection -------------------------------------------------------
    j = ic("DCIN_3P", ["VP", "VN", "PE"], "TerminalBlock_Phoenix:PhoenixContact_MC_1,5_3-G-3.81",
           mpn="MC 1,5/3-G-3,81", prefix="J", desc="DC input 9-36V")
    connect(j, {"VP": "VIN_RAW", "VN": "GND", "PE": "CHASSIS"})
    D("SMCJ36A", "GND", "VIN_RAW", fp="Diode_SMD:D_SMC", mpn="SMCJ36A")  # TVS (uni-dir)
    C("4.7nF 2kV", "GND", "CHASSIS", fp="Capacitor_SMD:C_1812_4532Metric")
    R("1M", "GND", "CHASSIS", fp="Resistor_SMD:R_1206_3216Metric")

    # Reverse polarity: LM74700 ideal diode controller + N-FET
    u = ic("LM74700", ["ANODE", "CATHODE", "GATE", "EN", "VCAP", "GND"], "Package_TO_SOT_SMD:SOT-23-6",
           mpn="LM74700QDBVRQ1", kicad_sym="Power_Management:LM74700-Q1")
    q = ic("NFET_RP", ["G", "S", "D"], "Package_TO_SOT_SMD:TDSON-8-1", mpn="BSC014N06NS", prefix="Q")
    connect(u, {"ANODE": "VIN_RAW", "CATHODE": "VIN_RP", "GATE": "RP_GATE", "EN": "VIN_RAW",
                "VCAP": "RP_VCAP", "GND": "GND"})
    connect(q, {"G": "RP_GATE", "S": "VIN_RAW", "D": "VIN_RP"})
    C("100nF", "RP_VCAP", "VIN_RAW")

    # eFuse: UV/OV/ILIM per variant
    ef = ic("TPS26630", ["IN", "OUT", "EN_UVLO", "OVP", "ILIM", "IMON", "PGOOD", "dVdT", "MODE", "GND"],
            "Package_SO:HTSSOP-24-1EP", mpn="TPS26630PWPR", desc=f"eFuse ILIM {v['efuse_ilim']}")
    connect(ef, {"IN": "VIN_RP", "OUT": "VIN_EF", "EN_UVLO": "EF_UV", "OVP": "EF_OV", "ILIM": "EF_ILIM",
                 "IMON": "EF_IMON", "PGOOD": "PG_VIN", "dVdT": "EF_DVDT", "MODE": "GND", "GND": "GND"})
    R("374k", "VIN_RP", "EF_UV"); R("39k", "EF_UV", "EF_OV"); R("10k", "EF_OV", "GND")  # UV≈8.5V OV≈38V
    R("1.8k", "EF_ILIM", "GND"); R("10k", "EF_IMON", "GND"); C("47nF", "EF_DVDT")
    R("100k", "PG_VIN", "3V3_SBY")
    decouple("VIN_RP", "1u", "1u")

    # Current/voltage monitor (85 V, I2C)
    R("5m 1% 2512", "VIN_EF", "VIN_PROT", fp="Resistor_SMD:R_2512_6332Metric")
    ina = ic("INA238", ["INP", "INN", "VBUS", "VS", "GND", "SCL", "SDA", "ALERT", "A0", "A1"],
             "Package_SO:MSOP-10_3x3mm_P0.5mm", mpn="INA238AIDGSR")
    connect(ina, {"INP": "VIN_EF", "INN": "VIN_PROT", "VBUS": "VIN_PROT", "VS": "3V3_SBY", "GND": "GND",
                  "SCL": "I2C1_SCL", "SDA": "I2C1_SDA", "ALERT": "VIN_ALERT#", "A0": "GND", "A1": "GND"})
    decouple("3V3_SBY", "100n")
    decouple("VIN_PROT", "100u", "100u", "10u", "10u")

    # ---- Standby rails ---------------------------------------------------------------------
    for name, mpn, out, rfb_top, amps in (("LMR36006", "LMR36006FSC5RNXRQ1", "3V3_SBY", "100k", 0.6),
                                          ("LMR36015", "LMR36015FSC5RNXR", "5V_SBY", "100k", 1.5)):
        b = ic(name, ["VIN", "EN", "SW", "BOOT", "VCC", "FB", "PG", "GND"], "Package_DFN_QFN:VQFN-HR-12",
               mpn=mpn, desc=f"{out} {amps}A buck")
        sw, boot, fb = f"{out}_SW", f"{out}_BOOT", f"{out}_FB"
        connect(b, {"VIN": "VIN_PROT", "EN": "VIN_PROT", "SW": sw, "BOOT": boot, "VCC": f"{out}_VCC",
                    "FB": fb, "PG": f"PG_{out}", "GND": "GND"})
        C("100nF", boot, sw); C("1uF", f"{out}_VCC")
        L("10uH", sw, out, fp="Inductor_SMD:L_Bourns_SRP5030T")
        R(rfb_top, out, fb); R("43.2k" if out == "3V3_SBY" else "24.3k", fb, "GND")
        decouple(out, "22u", "22u", "100n")

    # ---- 12 V main (4-switch buck-boost) ------------------------------------------------------
    bb = ic("LM5177", ["VIN", "EN_UVLO", "HO1", "HO2", "LO1", "LO2", "SW1", "SW2", "BOOT1", "BOOT2",
                       "CSA", "CSB", "VOUT", "FB", "COMP", "RT", "SS", "PGOOD", "VCC", "PGND", "AGND"],
            "Package_DFN_QFN:VQFN-28", mpn="LM5177RHFR",
            desc=f"12V buck-boost, {v['vin_pwr_max_a']}A")
    connect(bb, {"VIN": "VIN_PROT", "EN_UVLO": "RAIL12_EN", "HO1": "BB_HO1", "HO2": "BB_HO2",
                 "LO1": "BB_LO1", "LO2": "BB_LO2", "SW1": "BB_SW1", "SW2": "BB_SW2", "BOOT1": "BB_BOOT1",
                 "BOOT2": "BB_BOOT2", "CSA": "BB_CSA", "CSB": "12V_MAIN", "VOUT": "12V_MAIN", "FB": "BB_FB",
                 "COMP": "BB_COMP", "RT": "BB_RT", "SS": "BB_SS", "PGOOD": "PG_12V", "VCC": "BB_VCC",
                 "PGND": "GND", "AGND": "GND"})
    for i, (g, s, d) in enumerate((("BB_HO1", "BB_SW1", "VIN_PROT"), ("BB_LO1", "GND", "BB_SW1"),
                                   ("BB_HO2", "BB_SW2", "BB_CSA"), ("BB_LO2", "GND", "BB_SW2"))):
        nmos(f"Q_BB{i+1}", g, d, s, mpn="BSC037N08NS5", fp="Package_TO_SOT_SMD:TDSON-8-1")
    L(v["buckboost_inductor"], "BB_SW1", "BB_SW2", fp="Inductor_SMD:L_Bourns_SRP1770TA_16.9x16.9mm", mpn="per variant")
    R("2m 2512", "BB_CSA", "12V_MAIN", fp="Resistor_SMD:R_2512_6332Metric")
    C("100nF", "BB_BOOT1", "BB_SW1"); C("100nF", "BB_BOOT2", "BB_SW2"); C("2.2uF", "BB_VCC")
    R("110k", "12V_MAIN", "BB_FB"); R("10k", "BB_FB", "GND")
    R("20k", "BB_RT", "GND"); C("47nF", "BB_SS"); R("10k", "BB_COMP", "BB_COMP_RC"); C("10nF", "BB_COMP_RC")
    R("100k", "PG_12V", "3V3_SBY"); R("100k", "RAIL12_EN", "GND")
    decouple("12V_MAIN", "100u", "100u", "22u", "22u", "22u", "100n")
    # 12V_MAIN feeds the module VIN_PWR pins directly (see module.py).

    # ---- 5 V / 3.3 V main from 12 V ------------------------------------------------------------
    for out, ena, fbtop, fbbot in (("5V_MAIN", "RAIL12_EN", "73.2k", "10k"), ("3V3_MAIN", "RAIL12_EN", "45.3k", "10k")):
        b = ic("TPS56637", ["VIN", "EN", "SW", "BOOT", "FB", "SS", "PG", "MODE", "GND"],
               "Package_TO_SOT_SMD:SOT-583-8", mpn="TPS56637RPAR", desc=f"{out} 6A")
        connect(b, {"VIN": "12V_MAIN", "EN": "PG_12V", "SW": f"{out}_SW", "BOOT": f"{out}_BOOT",
                    "FB": f"{out}_FB", "SS": f"{out}_SS", "PG": f"PG_{out}", "MODE": "GND", "GND": "GND"})
        C("100nF", f"{out}_BOOT", f"{out}_SW"); C("22nF", f"{out}_SS")
        L("1.5uH", f"{out}_SW", out, fp="Inductor_SMD:L_Bourns_SRP7028A_7.3x6.6mm")
        R(fbtop, out, f"{out}_FB"); R(fbbot, f"{out}_FB", "GND")
        decouple(out, "47u", "47u", "22u", "100n")
        decouple("12V_MAIN", "10u", "100n")
