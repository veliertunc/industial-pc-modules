# 9. Troubleshooting

Start with the symptom and work down the table. Most checks run on the unit; `$TOKEN`, `ca.crt`
and the IP are the same ones the host app uses.

## 9.1 The host app can't reach a unit

| Check | Command / where | Fix |
|---|---|---|
| Link on the MGMT socket | `ip -br link show mgmt0` | Wrong socket. Remap the PCI paths ([guide 5](05-os-provisioning.md) §5.5) |
| Address | `ip -br addr show mgmt0` | `/etc/systemd/network/20-mgmt0.network` |
| Admin PC on the same subnet | `ping <ip>` from the PC | Add `192.168.250.x/24` to the PC's NIC |
| Agent running | `systemctl status ipc-agentd`, `journalctl -u ipc-agentd -b` | Config error is shown on start |
| Firewall | `nft list ruleset \| grep 8443` | 8443 is open on **mgmt0 only**, by design |
| TLS | `curl -v --cacert ca.crt https://<ip>:8443/api/v1/info` | `certificate verify failed`: wrong CA in the app, or the IP isn't in the SAN (re-issue, §6.5) |
| Token | HTTP 401 | The token isn't in `/etc/ipc/tokens.sha256`; issue a new one |
| Discovery empty | `avahi-browse -rt _ipc-agent._tcp` | mDNS doesn't cross routers; add the unit by IP |

Windows `curl` (schannel) may fail with exit code 60 against a private CA because of the
revocation check. Add `--ssl-no-revoke`. The host app uses rustls and is not affected.

## 9.2 Supervisor MCU shows "not connected"

```bash
$ ls -l /dev/ipc-mcu /dev/ipc-mcu-smp            # symlinks present?
$ lsusb -d 1209:5050                              # MCU enumerated?
$ journalctl -u ipc-iod -b | tail -30
```

| Symptom | Cause / fix |
|---|---|
| No `1209:5050` in `lsusb` | Hub not powered (3V3_MAIN), MCU not flashed, or the USB pins/HSI48 config is wrong ([guide 3](03-supervisor-firmware.md)) |
| Device present, no symlinks | udev rule not installed: `udevadm control --reload && udevadm trigger` |
| `permission denied` | `ipc` user not in `dialout`/`ipc`; re-run `provision.sh` |
| Repeated `link_up`/`link_down` events | USB cable or EMI on the hub; check the shield and ESD parts |
| ModemManager probing the port | The rule sets `ID_MM_DEVICE_IGNORE`; make sure the rule file is the provisioned one |

## 9.3 Unexpected resets or shutdowns

| Event in Logs & Events | Meaning | Action |
|---|---|---|
| `wdt_reset` (power) | The MCU reset the module because ipc-iod stopped kicking | Find out why the host hung (`journalctl -b -1 -p err`); raise `mcu_wdt_timeout_s` only if the boot is legitimately slow |
| `vin_low` → `power_fail_shutdown` | Input dropped below `vin_low_mv` | Check the supply and wiring; on IPC-13 AI make sure `vin_low_mv` ≈ 17000 |
| `btn_short` → shutdown | Front button pressed | Set `on_button_short = "ignore"` for public panels |
| No event, hard reboot | Kernel panic (`PANIC_TIMEOUT=10`) or the systemd hardware watchdog | `journalctl -b -1 -k`; check `/var/lib/systemd/pstore` |
| `overtemp` | Board temperature limit | Fan (`fan_present`, tach), airflow, cabinet ambient |

## 9.4 USB port dead

* In the host app, open **I/O & Power** and check the port: **fault** latched, or
  **power off**.
* A latched fault means the TPS2553 tripped repeatedly. Remove the device, then toggle the
  port off and on.
* `journalctl -u ipc-iod | grep usb` shows the fault/retry history.
* The power is fine but there is no data: `lsusb -t`. On IPC-7/11 check the module's
  USB3 port enables in the BIOS.

## 9.5 Display / touch

| Symptom | Check |
|---|---|
| Black panel, system up | `cat /sys/class/drm/card*-eDP-1/status`; backlight duty > 0 (I/O & Power); `BL_EN` on the scope |
| IPC-7 black, backlight on | PTN3460 configuration (EEPROM/strap) must match the panel's LVDS mapping (6/8-bit, VESA/JEIDA) |
| Wrong orientation | Kernel parameter `video=eDP-1:panel_orientation=…` ([guide 6](06-device-configuration.md) §6.2) |
| Kiosk blank | `systemctl status ipc-kiosk`; is `KIOSK_URL` reachable? (`curl` it locally) |
| Touch dead | `lsusb` shows the controller under the hub; `libinput list-devices`; HID_MULTITOUCH module loaded |

## 9.6 LLM

| Symptom | Fix |
|---|---|
| Backend "down" in the app | `systemctl status ollama` / `llama-server`; only one runs at a time (`Conflicts=`) |
| gpt-oss-120b very slow | `ollama ps` shows CPU → GTT not enlarged ([guide 7](07-local-llm.md) §7.2) or UMA too large in the BIOS |
| Out of memory loading 120b | Another model is loaded: `OLLAMA_MAX_LOADED_MODELS=1`, stop llama-server |
| Chat shows raw `<|channel|>` tokens | llama-server is missing `--jinja` |
| Pull fails on an air-gapped unit | Use `--offline-models` |

## 9.7 Updates

| Job error | Meaning |
|---|---|
| `bundle signature INVALID - rejected` | The bundle was signed with a different key than `/etc/ipc/update-ed25519.pub` |
| `bundle targets [...], this device is ...` | The bundle was built without this `--variant` |
| `hash mismatch for <file>` / `SHA-256 mismatch` | The file was corrupted in transfer; rebuild or recopy |
| MCU: `not an MCUboot image (bad magic)` / `TLV info not found` | You uploaded `zephyr.bin`, not `zephyr.signed.bin` |
| MCU: `supervisor did not come back with the new image` | The new firmware didn't confirm itself and MCUboot reverted. Read its log over SWD/RTT |

## 9.8 Collect a support bundle

```bash
# D=/tmp/ipc-support-$(hostname)-$(date +%F); mkdir -p $D
# cp /etc/ipc/*.toml /etc/nftables.conf $D/; cp -r /etc/systemd/network $D/
# journalctl -b --no-pager > $D/journal-this-boot.txt
# journalctl -b -1 -p warning --no-pager > $D/journal-prev-boot-warn.txt
# sqlite3 /var/lib/ipc/ipc.db 'select * from events order by ts_ms desc limit 2000' > $D/events.txt
# for c in "lspci -nnk" "lsusb -t" "ip -d addr" "sensors" "uname -a" "ollama ps"; do
    echo "## $c"; $c 2>&1; done > $D/system.txt
# tar czf $D.tgz -C /tmp $(basename $D) && echo $D.tgz
```

The bundle does **not** contain `tokens.sha256` or the TLS key. Keep it that way when you
add files.
