"""M.2 M-key NVMe (PCIe x4) and M.2 E-key (Wi-Fi/BT, PCIe x1 + USB2)."""
from .parts import N, connect, decouple, ic, pullup


def storage_block(v):
    mk = ["3V3", "GND"] + [f"PER{i}_{p}" for i in range(4) for p in ("P", "N")] + \
         [f"PET{i}_{p}" for i in range(4) for p in ("P", "N")] + \
         ["REFCLK_P", "REFCLK_N", "PERST#", "CLKREQ#", "PEWAKE#", "SUSCLK", "LED1#", "PEDET"]
    m = ic("M2_M_KEY", mk, "Connector_M.2:M.2_M-Key_2280", mpn="TE 2199230-4", prefix="J",
           desc=f"NVMe {v['nvme']}")
    lanes = [4, 5, 6, 7]
    for i, lane in enumerate(lanes):
        for p in ("P", "N"):
            # Host TX -> device PER (AC caps on host/module side), device PET -> host RX (caps on SSD)
            m[f"PER{i}_{p}"] += N(f"PCIE{lane}_TX_{p}")
            m[f"PET{i}_{p}"] += N(f"PCIE{lane}_RX_{p}")
    connect(m, {"3V3": "3V3_MAIN", "GND": "GND", "REFCLK_P": "PCIE_REFCLK2_P", "REFCLK_N": "PCIE_REFCLK2_N",
                "PERST#": "PCIE_PERST#", "CLKREQ#": "PCIE_CLKREQ2#", "PEWAKE#": "PCIE_WAKE#",
                "SUSCLK": "GND", "LED1#": "NVME_LED#", "PEDET": "NVME_PEDET"})
    pullup("PCIE_CLKREQ2#", "3V3_MAIN", "10k")
    decouple("3V3_MAIN", "47u", "47u", "10u", "100n")

    ek = ["3V3", "GND", "PET0_P", "PET0_N", "PER0_P", "PER0_N", "REFCLK_P", "REFCLK_N", "PERST#", "CLKREQ#",
          "PEWAKE#", "USB_DP", "USB_DM", "W_DISABLE1#", "W_DISABLE2#"]
    e = ic("M2_E_KEY", ek, "Connector_M.2:M.2_E-Key_2230", mpn="TE 2199119-4", prefix="J", desc="Wi-Fi/BT (option)")
    connect(e, {"3V3": "3V3_MAIN", "GND": "GND", "PER0_P": "PCIE2_TX_P", "PER0_N": "PCIE2_TX_N",
                "PET0_P": "PCIE2_RX_P", "PET0_N": "PCIE2_RX_N", "REFCLK_P": "PCIE_REFCLK3_P",
                "REFCLK_N": "PCIE_REFCLK3_N", "PERST#": "PCIE_PERST#", "CLKREQ#": "PCIE_CLKREQ3#",
                "PEWAKE#": "PCIE_WAKE#", "USB_DP": "HUB_DN3_P", "USB_DM": "HUB_DN3_N",
                "W_DISABLE1#": "3V3_MAIN", "W_DISABLE2#": "3V3_MAIN"})
    pullup("PCIE_CLKREQ3#", "3V3_MAIN", "10k")
    decouple("3V3_MAIN", "22u", "100n")
