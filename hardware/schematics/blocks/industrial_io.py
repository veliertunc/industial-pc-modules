"""Isolated industrial I/O: 8x DI (ISO1212) and 4x DO (ISO7740 + TPS4H160)."""
from .parts import C, D, N, R, connect, decouple, ic, pullup


def industrial_io_block(v):
    # ---- Field terminals -----------------------------------------------------------------------
    tdi = ic("TB_10P_DI", [f"DI{i}" for i in range(8)] + ["COM1", "COM2"],
             "TerminalBlock_Phoenix:PhoenixContact_MC_1,5_10-G-3.5", mpn="MC 1,5/10-G-3,5", prefix="J",
             desc="Digital inputs 24V")
    for i in range(8):
        tdi[f"DI{i}"] += N(f"FIELD_DI{i}")
    tdi["COM1"] += N("FIELD_GND"); tdi["COM2"] += N("FIELD_GND")

    tdo = ic("TB_10P_DO", [f"DO{i}" for i in range(4)] + ["24V_1", "24V_2", "FGND_1", "FGND_2", "FGND_3", "PE"],
             "TerminalBlock_Phoenix:PhoenixContact_MC_1,5_10-G-3.5", mpn="MC 1,5/10-G-3,5", prefix="J",
             desc="Digital outputs + field supply")
    for i in range(4):
        tdo[f"DO{i}"] += N(f"FIELD_DO{i}")
    connect(tdo, {"24V_1": "FIELD_24V_IN", "24V_2": "FIELD_24V_IN", "FGND_1": "FIELD_GND", "FGND_2": "FIELD_GND",
                  "FGND_3": "FIELD_GND", "PE": "CHASSIS"})
    D("SMBJ33A", "FIELD_GND", "FIELD_24V_IN", fp="Diode_SMD:D_SMB", mpn="SMBJ33A")
    D("SS110 (rev. pol.)", "FIELD_24V_IN", "FIELD_24V", fp="Diode_SMD:D_SMA")
    decouple("FIELD_24V", "10u", "100n", gnd="FIELD_GND")

    # ---- Digital inputs: 4x ISO1212 (2 channels each) -------------------------------------------
    for k in range(4):
        u = ic("ISO1212", ["SENSE1", "IN1", "SENSE2", "IN2", "FGND", "VCC1", "OUT1", "OUT2", "EN", "GND1"],
               "Package_SO:SSOP-16_3.9x4.9mm_P0.635mm", mpn="ISO1212DBQR", desc=f"DI{2*k}/DI{2*k+1}")
        a, b = 2 * k, 2 * k + 1
        connect(u, {"FGND": "FIELD_GND", "VCC1": "3V3_SBY", "OUT1": f"DI{a}", "OUT2": f"DI{b}",
                    "EN": "3V3_SBY", "GND1": "GND"})
        for ch, pin_s, pin_i in ((a, "SENSE1", "IN1"), (b, "SENSE2", "IN2")):
            R("562 1%", f"FIELD_DI{ch}", f"DI{ch}_SENSE", fp="Resistor_SMD:R_0805_2012Metric")  # R_SENSE
            u[pin_s] += N(f"DI{ch}_SENSE")
            R("1k 1%", f"DI{ch}_SENSE", f"DI{ch}_IN", fp="Resistor_SMD:R_1206_3216Metric")      # R_THR (Type 1/3)
            u[pin_i] += N(f"DI{ch}_IN")
            C("10nF 100V", f"FIELD_DI{ch}", "FIELD_GND", fp="Capacitor_SMD:C_0603_1608Metric")
        decouple("3V3_SBY", "100n")

    # ---- Digital outputs ---------------------------------------------------------------------
    iso = ic("ISO7740", ["VCC1", "GND1", "INA", "INB", "INC", "IND", "VCC2", "GND2", "OUTA", "OUTB", "OUTC",
                         "OUTD", "EN2"], "Package_SO:SOIC-16W_7.5x10.3mm_P1.27mm", mpn="ISO7740DWR")
    connect(iso, {"VCC1": "3V3_SBY", "GND1": "GND", "INA": "DO0_EN", "INB": "DO1_EN", "INC": "DO2_EN",
                  "IND": "DO3_EN", "VCC2": "FIELD_3V3", "GND2": "FIELD_GND", "OUTA": "FDO0_EN",
                  "OUTB": "FDO1_EN", "OUTC": "FDO2_EN", "OUTD": "FDO3_EN", "EN2": "FIELD_3V3"})
    for i in range(4):
        R("100k", f"DO{i}_EN", "GND")  # outputs off while MCU is in reset
    ldo = ic("TPS7A2533", ["IN", "EN", "OUT", "GND"], "Package_TO_SOT_SMD:SOT-23-5", mpn="TPS7A2533DBVR",
             desc="Field-side 3.3V")
    connect(ldo, {"IN": "FIELD_24V", "EN": "FIELD_24V", "OUT": "FIELD_3V3", "GND": "FIELD_GND"})
    decouple("FIELD_3V3", "1u", "100n", gnd="FIELD_GND")

    hs = ic("TPS4H160", ["VS", "EN1", "EN2", "EN3", "EN4", "OUT1", "OUT2", "OUT3", "OUT4", "DIAG_EN", "SEL1",
                         "SEL2", "SNS", "FLT", "ILIM", "LATCH", "GND"], "Package_SO:HTSSOP-28-1EP",
            mpn="TPS4H160AQPWPRQ1", desc="Quad 24V high-side 0.5A")
    connect(hs, {"VS": "FIELD_24V", "DIAG_EN": "FIELD_3V3", "SEL1": "FIELD_GND", "SEL2": "FIELD_GND",
                 "SNS": "FDO_SNS", "FLT": "FDO_FLT", "ILIM": "FDO_ILIM", "LATCH": "FIELD_GND", "GND": "FIELD_GND"})
    for i in range(4):
        hs[f"EN{i+1}"] += N(f"FDO{i}_EN")
        hs[f"OUT{i+1}"] += N(f"FIELD_DO{i}")
        D("SS110 (freewheel)", "FIELD_GND", f"FIELD_DO{i}", fp="Diode_SMD:D_SMA")
    R("1k", "FDO_SNS", "FIELD_GND"); R("15k", "FDO_ILIM", "FIELD_GND"); pullup("FDO_FLT", "FIELD_3V3", "10k")
    decouple("FIELD_24V", "1u", "100n", gnd="FIELD_GND")

    back = ic("ISO7710", ["VCC1", "GND1", "OUT", "VCC2", "GND2", "IN"], "Package_SO:SOIC-8_3.9x4.9mm_P1.27mm",
              mpn="ISO7710DR", desc="DO fault back-channel")
    connect(back, {"VCC1": "3V3_SBY", "GND1": "GND", "OUT": "DO_FAULT#", "VCC2": "FIELD_3V3", "GND2": "FIELD_GND",
                   "IN": "FDO_FLT"})
