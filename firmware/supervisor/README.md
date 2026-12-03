# Supervisor MCU firmware (STM32G474, Zephyr v3.7 LTS)

Responsibilities: module power sequencing, front button, host watchdog, VIN/IIN and temperature
monitoring, fan curve, backlight PWM, USB port power/over-current handling, 8 DI / 4 DO,
board-ID EEPROM, JSON host link (CDC-ACM #0) and MCUboot DFU via SMP (CDC-ACM #1).

## Build & flash

```bash
west init -m https://github.com/zephyrproject-rtos/zephyr --mr v3.7-branch zephyrproject
cd zephyrproject && west update && west zephyr-export && pip install -r zephyr/scripts/requirements.txt
west build -p -b nucleo_g474re --sysbuild /path/to/firmware/supervisor
west flash                                   # flashes MCUboot + signed app (first time, via ST-LINK)
```

Output for field updates: `build/supervisor/zephyr/zephyr.signed.bin` — upload it from the
host app (Updates → MCU firmware) or manually:

```bash
mcumgr --conntype serial --connstring "dev=/dev/ipc-mcu-smp,baud=115200,mtu=512" image upload zephyr.signed.bin
mcumgr ... image list            # note hash of slot 1
mcumgr ... image test <hash>
mcumgr ... reset                 # MCUboot swaps; the app confirms itself after a clean init
```

If the new image fails to initialise (no confirm), MCUboot reverts on the next reset
(the IWDG guarantees that reset happens).

## Board ID

Program the AT24C02 at manufacture, e.g. from Linux via the module SMBus or with a
programming jig: ASCII `IPC-7`, `IPC-11` or `IPC-13` at offset 0, NUL-terminated.

## Files

| File | Purpose |
|---|---|
| `src/power.c` | S-state tracking, rail enable, auto power-on, button, host watchdog, safe state |
| `src/io.c` | DI debounce (20 ms), DO control, USB EN/FAULT with retry and latch-off |
| `src/monitor.c` | INA238, TMP1075 ×2, fan curve + tach, backlight, board ID |
| `src/host_link.c` | JSON protocol over CDC-ACM #0 |
| `src/config.c` | persisted settings (NVS) |
| `boards/nucleo_g474re.overlay` | pin map, PWM, USB composite, flash partitions |

> Not yet built in CI — verify against your Zephyr checkout (partition overlay, HSI48 USB clock
> source and pinctrl names can differ between Zephyr releases).
