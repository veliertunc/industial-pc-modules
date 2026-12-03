"""STM32G474 supervisor MCU. Pin map MUST match firmware/supervisor/boards/*.overlay."""
from .parts import C, D, N, R, connect, decouple, ic, nmos, pullup

# MCU port pin -> carrier net (same table as the firmware devicetree overlay)
MCU_PINMAP = {
    # digital inputs (from ISO1212 OUTx, active high)
    "PC0": "DI0", "PC1": "DI1", "PC2": "DI2", "PC3": "DI3",
    "PC6": "DI4", "PC7": "DI5", "PC8": "DI6", "PC9": "DI7",
    # digital outputs (to ISO7740 inputs) + shared fault (from ISO7710)
    "PB0": "DO0_EN", "PB1": "DO1_EN", "PB2": "DO2_EN", "PB10": "DO3_EN", "PB11": "DO_FAULT#",
    # USB port power
    "PB12": "USB1_EN", "PB13": "USB2_EN", "PB14": "USB3_EN", "PB15": "USB4_EN",
    "PC10": "USB1_FLT#", "PC11": "USB2_FLT#", "PC12": "USB3_FLT#", "PD2": "USB4_FLT#",
    # module power control
    "PA8": "MOD_PWRBTN#", "PA9": "MOD_SYS_RESET#", "PA10": "MOD_SUS_S3#", "PA15": "MOD_SUS_S5#",
    "PC13": "FRONT_BTN#",
    # rails
    "PB4": "RAIL12_EN", "PB5": "BL_SEL_MCU", "PB6": "PG_12V",
    # display, fan, misc
    "PC4": "BL_EN_MCU", "PA6": "BL_PWM_MCU", "PA0": "FAN_PWM", "PA1": "FAN_TACH",
    "PA5": "LED_STATUS", "PC5": "VIN_ALERT#",
    # buses
    "PB8": "I2C1_SCL", "PB9": "I2C1_SDA", "PA11": "MCU_USB_N", "PA12": "MCU_USB_P",
    "PA13": "SWDIO", "PA14": "SWCLK", "PB3": "SWO",
}


def supervisor_block(v):
    pins = list(MCU_PINMAP) + ["VDD1", "VDD2", "VDD3", "VDDA", "VREFP", "VSS1", "VSS2", "VSSA", "NRST",
                               "BOOT0", "VBAT"]
    u = ic("STM32G474RET6", pins, "Package_QFP:LQFP-64_10x10mm_P0.5mm", mpn="STM32G474RET6",
           kicad_sym="MCU_ST_STM32G4:STM32G474RETx", desc="Supervisor MCU")
    connect(u, MCU_PINMAP)
    for p in ("VDD1", "VDD2", "VDD3", "VBAT"):
        u[p] += N("3V3_SBY")
    for p in ("VSS1", "VSS2", "VSSA"):
        u[p] += N("GND")
    connect(u, {"VDDA": "3V3_SBY_A", "VREFP": "3V3_SBY_A", "NRST": "MCU_NRST", "BOOT0": "MCU_BOOT0"})
    from .parts import FB
    FB("600R@100MHz", "3V3_SBY", "3V3_SBY_A")
    decouple("3V3_SBY", "4.7u", "100n", "100n", "100n", "100n")
    decouple("3V3_SBY_A", "1u", "100n")
    C("100nF", "MCU_NRST"); R("10k", "MCU_BOOT0", "GND")

    # SWD (Tag-Connect TC2030-IDC-NL)
    swd = ic("TC2030", ["VCC", "SWDIO", "NRST", "SWCLK", "GND", "SWO"], "Connector:Tag-Connect_TC2030-IDC-NL_2x03_P1.27mm_Vertical",
             mpn="TC2030-IDC-NL", prefix="J")
    connect(swd, {"VCC": "3V3_SBY", "SWDIO": "SWDIO", "NRST": "MCU_NRST", "SWCLK": "SWCLK", "GND": "GND",
                  "SWO": "SWO"})

    # Module control: MCU drives open-drain directly (STM32 FT pins); module has its own pull-ups.
    pullup("MOD_SUS_S3#", "3V3_SBY", "100k"); pullup("MOD_SUS_S5#", "3V3_SBY", "100k")

    # Front button + status LED
    btn = ic("SW_PUSH_IP67", ["A", "B", "LED_A", "LED_K"], "Button_Switch_THT:Panel_Pushbutton_16mm",
             mpn="Panel pushbutton 16 mm IP67 w/ LED", prefix="SW")
    connect(btn, {"A": "FRONT_BTN#", "B": "GND", "LED_A": "LED_STATUS_A", "LED_K": "GND"})
    pullup("FRONT_BTN#", "3V3_SBY", "10k"); C("100nF", "FRONT_BTN#")
    R("150", "LED_STATUS", "LED_STATUS_A")

    # Fan: 4-pin PWM header(s), open-drain PWM, tach pull-up to 3.3 V
    for i in range(max(v["fans"], 1)):
        j = ic("FAN_4P", ["GND", "12V", "TACH", "PWM"], "Connector_JST:JST_PH_B4B-PH-K_1x04_P2.00mm_Vertical",
               mpn="B4B-PH-K-S", prefix="J", desc="Fan header" + (" (DNP)" if v["fans"] == 0 else ""))
        connect(j, {"GND": "GND", "12V": "FAN_12V", "TACH": "FAN_TACH", "PWM": "FAN_PWM"})
    R("0", "12V_MAIN", "FAN_12V", fp="Resistor_SMD:R_0805_2012Metric")
    pullup("FAN_TACH", "3V3_SBY", "10k")

    # Board-ID EEPROM + temperature sensors
    ee = ic("AT24C02", ["A0", "A1", "A2", "GND", "SDA", "SCL", "WP", "VCC"], "Package_SO:SOIC-8_3.9x4.9mm_P1.27mm",
            mpn="AT24C02D-SSHM-T", desc=f"Board ID = {v['board_id']}")
    connect(ee, {"A0": "GND", "A1": "GND", "A2": "GND", "GND": "GND", "SDA": "I2C1_SDA", "SCL": "I2C1_SCL",
                 "WP": "3V3_SBY", "VCC": "3V3_SBY"})
    for addr_pin, name in (("GND", "board"), ("3V3_SBY", "inlet")):
        t = ic("TMP1075", ["SDA", "SCL", "ALERT", "GND", "A2", "A1", "A0", "VCC"], "Package_SO:VSSOP-8_3x3mm_P0.65mm",
               mpn="TMP1075DGKR", desc=f"Temp sensor ({name})")
        connect(t, {"SDA": "I2C1_SDA", "SCL": "I2C1_SCL", "ALERT": "TEMP_ALERT#", "GND": "GND", "A2": "GND",
                    "A1": "GND", "A0": addr_pin, "VCC": "3V3_SBY"})
        decouple("3V3_SBY", "100n")
    pullup("I2C1_SCL", "3V3_SBY", "2.2k"); pullup("I2C1_SDA", "3V3_SBY", "2.2k")
    pullup("TEMP_ALERT#", "3V3_SBY", "10k"); pullup("VIN_ALERT#", "3V3_SBY", "10k")

    # MCU USB to internal hub port 2 (series 22R)
    R("22", "MCU_USB_P", "HUB_DN2_P"); R("22", "MCU_USB_N", "HUB_DN2_N")
    return u
