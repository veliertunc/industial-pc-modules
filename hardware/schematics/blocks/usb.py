"""4x external USB 3.2 Gen1 Type-A with per-port power switching + internal USB2 hub."""
from .parts import C, N, R, connect, decouple, ic, pullup


def usb_block(v):
    for port in range(4):
        n = port + 1
        sw = ic("TPS2553", ["IN", "GND", "EN", "FAULT#", "ILIM", "OUT"], "Package_TO_SOT_SMD:SOT-23-6",
                mpn="TPS2553DBVR", desc=f"USB{n} power switch ~1.1A")
        connect(sw, {"IN": "5V_MAIN", "GND": "GND", "EN": f"USB{n}_EN", "FAULT#": f"USB{n}_FLT#",
                     "ILIM": f"USB{n}_ILIM", "OUT": f"VBUS{n}"})
        R("22.1k", f"USB{n}_ILIM", "GND")
        pullup(f"USB{n}_FLT#", "3V3_SBY", "10k")
        R("100k", f"USB{n}_EN", "GND")  # ports off until MCU enables
        decouple("5V_MAIN", "1u", "100n")
        C("150uF 10V", f"VBUS{n}", fp="Capacitor_Tantalum_SMD:CP_EIA-7343-31_Kemet-D")
        C("10uF", f"VBUS{n}", fp="Capacitor_SMD:C_0805_2012Metric")

        con = ic("USB3_A", ["VBUS", "DM", "DP", "GND", "SSRXN", "SSRXP", "GND_DRAIN", "SSTXN", "SSTXP", "SHIELD"],
                 "Connector_USB:USB3_A_Molex_48393-001", mpn="Molex 48393-0003", prefix="J",
                 desc=f"USB{n} Type-A")
        # Connector SSTX = host transmit (module TX); SSRX = host receive (module RX, AC caps here)
        connect(con, {"VBUS": f"VBUS{n}", "DM": f"USB{port}_N", "DP": f"USB{port}_P", "GND": "GND",
                      "GND_DRAIN": "GND", "SSTXN": f"USB_SS{port}_TX_N", "SSTXP": f"USB_SS{port}_TX_P",
                      "SSRXN": f"USB{n}_SSRX_N_C", "SSRXP": f"USB{n}_SSRX_P_C", "SHIELD": "CHASSIS"})
        C("100nF", f"USB{n}_SSRX_P_C", f"USB_SS{port}_RX_P"); C("100nF", f"USB{n}_SSRX_N_C", f"USB_SS{port}_RX_N")

        esd_ss = ic("TPD4EUSB30", ["D1P", "D1N", "D2P", "D2N", "GND"], "Package_SON:USON-10_2.5x1.0mm_P0.5mm",
                    mpn="TPD4EUSB30DQAR")
        connect(esd_ss, {"D1P": f"USB_SS{port}_TX_P", "D1N": f"USB_SS{port}_TX_N",
                         "D2P": f"USB{n}_SSRX_P_C", "D2N": f"USB{n}_SSRX_N_C", "GND": "GND"})
        esd_hs = ic("TPD2EUSB30", ["DP", "DM", "GND"], "Package_TO_SOT_SMD:SOT-23", mpn="TPD2EUSB30DRTR")
        connect(esd_hs, {"DP": f"USB{port}_P", "DM": f"USB{port}_N", "GND": "GND"})

    # Module over-current inputs: wired-AND of port faults per pair
    R("0", "USB1_FLT#", "USB_OC01#"); R("0", "USB3_FLT#", "USB_OC23#")

    # ---- Internal USB2 hub (module USB4) -----------------------------------------------------
    hub = ic("USB2514B", ["USBUP_DP", "USBUP_DM",
                          "USBDN1_DP", "USBDN1_DM", "USBDN2_DP", "USBDN2_DM",
                          "USBDN3_DP", "USBDN3_DM", "USBDN4_DP", "USBDN4_DM",
                          "XTALIN", "XTALOUT", "RESET_N", "VBUS_DET", "RBIAS", "SUSP_IND",
                          "VDD33", "VDDA33", "CRFILT", "PLLFILT", "VSS"],
             "Package_DFN_QFN:QFN-36-1EP_6x6mm_P0.5mm", mpn="USB2514B-AEZC",
             kicad_sym="Interface_USB:USB2514B_Bi")
    connect(hub, {"USBUP_DP": "USB4_P", "USBUP_DM": "USB4_N",
                  "USBDN1_DP": "HUB_DN1_P", "USBDN1_DM": "HUB_DN1_N",
                  "USBDN2_DP": "HUB_DN2_P", "USBDN2_DM": "HUB_DN2_N",
                  "USBDN3_DP": "HUB_DN3_P", "USBDN3_DM": "HUB_DN3_N",
                  "USBDN4_DP": "HUB_DN4_P", "USBDN4_DM": "HUB_DN4_N",
                  "XTALIN": "HUB_XI", "XTALOUT": "HUB_XO", "RESET_N": "PG_3V3_MAIN", "VBUS_DET": "PG_3V3_MAIN",
                  "RBIAS": "HUB_RBIAS", "SUSP_IND": "HUB_SUSP", "VDD33": "3V3_MAIN", "VDDA33": "3V3_MAIN",
                  "CRFILT": "HUB_CRFILT", "PLLFILT": "HUB_PLLFILT", "VSS": "GND"})
    x = ic("XTAL_24M", ["1", "2", "GND"], "Crystal:Crystal_SMD_3225-4Pin_3.2x2.5mm", mpn="24MHz 20ppm 12pF", prefix="Y")
    connect(x, {"1": "HUB_XI", "2": "HUB_XO", "GND": "GND"})
    C("18pF", "HUB_XI"); C("18pF", "HUB_XO"); R("1M", "HUB_XI", "HUB_XO")
    R("12k 1%", "HUB_RBIAS", "GND"); C("1uF", "HUB_CRFILT"); C("1uF", "HUB_PLLFILT")
    decouple("3V3_MAIN", "4.7u", "100n", "100n", "100n")

    # Hub port 1 -> touch connector, port 4 -> service header (port 2: MCU, port 3: M.2 E-key BT)
    t = ic("TOUCH_6P", ["5V", "DM", "DP", "GND", "RST#", "SHIELD"], "Connector_FFC-FPC:Hirose_FH12-6S-0.5SH_1x06-1MP_P0.50mm_Horizontal",
           mpn="FH12-6S-0.5SH", prefix="J", desc="PCAP touch (USB HID)")
    connect(t, {"5V": "5V_MAIN", "DM": "HUB_DN1_N", "DP": "HUB_DN1_P", "GND": "GND", "RST#": "PG_5V_MAIN",
                "SHIELD": "CHASSIS"})
    s = ic("SVC_USB_4P", ["5V", "DM", "DP", "GND"], "Connector_JST:JST_SH_SM04B-SRSS-TB_1x04-1MP_P1.00mm_Horizontal",
           mpn="SM04B-SRSS-TB", prefix="J", desc="Internal service USB")
    connect(s, {"5V": "5V_MAIN", "DM": "HUB_DN4_N", "DP": "HUB_DN4_P", "GND": "GND"})
    return hub
