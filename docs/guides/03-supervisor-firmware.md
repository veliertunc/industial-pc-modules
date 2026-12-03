# 3. Supervisor firmware (STM32G474, Zephyr + MCUboot)

Source: `firmware/supervisor/`. The image is built with **sysbuild**, which produces the
MCUboot bootloader and a signed application in one go.

## 3.1 Toolchain (once per workstation)

```bash
$ pip install west
$ west init -m https://github.com/zephyrproject-rtos/zephyr --mr v3.7-branch ~/zephyrproject
$ cd ~/zephyrproject && west update && west zephyr-export
$ pip install -r zephyr/scripts/requirements.txt
$ west sdk install            # Zephyr SDK (arm-zephyr-eabi toolchain)
```

## 3.2 Production signing key: do this before the first real unit

By default, sysbuild signs with MCUboot's **public development key**. Anyone can sign images
that a device built that way will accept. For production, generate your own key:

```bash
$ pip install imgtool
$ imgtool keygen -k ~/ipc-keys/ipc-mcu.pem -t ecdsa-p256      # keep offline / in a vault
```

Then point `firmware/supervisor/sysbuild.conf` at the key:

```
SB_CONFIG_BOOT_SIGNATURE_KEY_FILE="/abs/path/ipc-keys/ipc-mcu.pem"
```

The public half is compiled into MCUboot. A unit flashed with one key only accepts updates
signed with that key, so **losing the key means re-flashing over SWD**.

## 3.3 Build

```bash
$ cd ~/zephyrproject
$ west build -p -b nucleo_g474re --sysbuild /path/to/repo/firmware/supervisor
```

Artifacts:

| File | Use |
|---|---|
| `build/merged.hex` | Factory flash (MCUboot + app) |
| `build/supervisor/zephyr/zephyr.signed.bin` | Field update over SMP (host app / mcumgr) |

The version comes from `firmware/supervisor/VERSION`. Bump it for every release, because the
host app shows it and MCUboot can enforce downgrade protection.

**The board target:** the carrier uses the NUCLEO-G474RE pin map via
`boards/nucleo_g474re.overlay`, so the same build runs on a Nucleo for development. Once the
carrier is frozen, consider a dedicated board definition (`boards/ipc/ipc_carrier/`) so that
unused Nucleo peripherals are not enabled.

## 3.4 Factory flash (SWD, TC2030)

```bash
$ west flash --runner openocd               # or: --runner stm32cubeprogrammer
# without west:
$ STM32_Programmer_CLI -c port=SWD mode=UR -w build/merged.hex -v -rst
```

Then program the board-ID EEPROM once per board. This is done from the module once Linux runs
(the EEPROM sits on the MCU's I²C1, so write it through a jig or a temporary MCU shell
command), or with a programmer clip before assembly. The contents are ASCII `IPC-7`, `IPC-11`
or `IPC-13`, NUL-terminated, at offset 0.

Optionally, set the read-out protection to **RDP level 1** after flashing, so the firmware
cannot be read back over SWD. Note that RDP 1 → 0 performs a mass erase.

## 3.5 Field update (over Ethernet)

**From the host app:** open *Updates → MCU firmware*, pick `zephyr.signed.bin`, and click
*Upload*. ipc-agentd checks the MCUboot header and runs:

```
mcumgr image upload → image list → image test <hash> → reset → wait for /dev/ipc-mcu → confirm
```

**Manually on the unit:**

```bash
# C="--conntype serial --connstring dev=/dev/ipc-mcu-smp,baud=115200,mtu=512"
# mcumgr $C image upload zephyr.signed.bin
# mcumgr $C image list               # copy the hash of slot 1
# mcumgr $C image test <hash>
# mcumgr $C reset
```

If the new image does not confirm itself after a clean start, MCUboot reverts to the old
image on the next reset, and the IWDG makes sure that reset happens.

## 3.6 Runtime settings (persisted in NVS)

Change them from the host or the unit through ipc-iod, without reflashing:

| Key | Meaning | Default |
|---|---|---|
| `wdt_s` | Host watchdog: pulse `SYS_RESET#` if ipc-iod stops kicking (0 = off). Armed by the first kick in S0 | 120 |
| `auto_on` | Pulse `PWRBTN#` once VIN is good and the module sits in S5 (unattended cabinets) | 1 |
| `do_safe` | DO bitmask applied when the module leaves S0 or the watchdog fires | 0 |
| `vin_low_mv` | Power-fail threshold; ipc-iod shuts down gracefully when it trips. Set it to ≈ 17000 on IPC-13 AI (18–36 V input) | 8500 |
| `fan_present` | Enables the fan curve and tach alarm. Set it to 0 on the fanless IPC-7 | 1 |

```bash
# echo '{"op":"mcu_cfg","key":"wdt_s","val":60,"save":true}' | socat - UNIX-CONNECT:/run/ipc/iod.sock
```

## Checklist

- [ ] Production key generated, stored offline, and set in `sysbuild.conf`
- [ ] `VERSION` bumped; release built from a clean tree
- [ ] Factory flash + board-ID EEPROM written; RDP level decided
- [ ] Field update tested once (upload, test, reset, confirm) and rollback tested with a bad image
