# 6. Device configuration

Everything that can be changed on a provisioned unit, where it lives, and how to apply it.
Configuration files are TOML in `/etc/ipc/`, and the templates are in `linux/config/`.
`provision.sh` never overwrites an existing `agentd.toml`, `iod.toml` or `sysmond.toml`, so
your edits survive re-provisioning.

| File | Owner | Apply with |
|---|---|---|
| `/etc/ipc/device.toml` | Identity (variant, serial, display) | `systemctl restart ipc-agentd` |
| `/etc/ipc/agentd.toml` | Management API, firmware tool, LLM backends, managed services | `systemctl restart ipc-agentd` |
| `/etc/ipc/iod.toml` | Supervisor link, watchdog, button, power-fail, MCU settings | `systemctl restart ipc-iod` |
| `/etc/ipc/sysmond.toml` | Sampling, retention, alert thresholds | `systemctl restart ipc-sysmond` |
| `/etc/ipc/tokens.sha256` | API tokens (hashes) | read on every request; no restart needed |
| `/etc/ipc/tls/agent.{crt,key}` | HTTPS identity | `systemctl restart ipc-agentd` |
| `/etc/systemd/network/*` | mgmt0 / plant0 | `networkctl reload` |
| `/etc/nftables.conf` | Firewall | `systemctl reload nftables` |
| `/etc/ipc/kiosk.env` | Kiosk URL | `systemctl restart ipc-kiosk` |

You can restart services from the host app (**Services** tab) as well.

## 6.1 Network

**Change the management IP:**

```bash
# sed -i 's|^Address=.*|Address=192.168.250.42/24|' /etc/systemd/network/20-mgmt0.network
# networkctl reload && networkctl reconfigure mgmt0
```

The TLS certificate contains the IP in its SAN. Re-issue it (§6.5), or connect by
`hostname.local`, which is also in the SAN.

**A static plant address** instead of DHCP (`/etc/systemd/network/21-plant0.network`):

```ini
[Network]
Address=10.20.0.15/24
Gateway=10.20.0.1
DNS=10.20.0.1
```

**Open a port on the plant network**, for example OPC UA or Modbus/TCP. Edit
`/etc/nftables.conf`:

```
iifname "plant0" tcp dport { 4840, 502 } accept
```

Then run `nft -c -f /etc/nftables.conf && systemctl reload nftables`. Keep 8443 (the agent)
and 22 (SSH) on **mgmt0 only**.

**Time:** chrony is installed. Point it at the plant's NTP server
(`/etc/chrony/sources.d/plant.sources`: `server 10.20.0.1 iburst`). Event timestamps in the
host app come from the unit, so time sync matters.

## 6.2 Display and kiosk

| Need | Do |
|---|---|
| Different kiosk page (your HMI) | `KIOSK_URL=http://127.0.0.1:3000` in `/etc/ipc/kiosk.env`, then restart `ipc-kiosk` |
| Default kiosk on IPC-13 AI | `http://127.0.0.1:8080`, the llama.cpp web chat ([guide 7](07-local-llm.md)) |
| No local UI | `systemctl disable --now ipc-kiosk && systemctl set-default multi-user.target` |
| Portrait mounting | Kernel parameter `video=eDP-1:panel_orientation=right_side_up` (or `left_side_up`), then `update-grub` |
| Brightness | Host app **I/O & Power** → Backlight, or `POST /api/v1/io/backlight {"duty":60}` |
| Touch not working | `lsusb` must show the touch controller under the hub; `libinput list-devices` |

The connector is `eDP-1` on every variant. IPC-7's LVDS panel sits behind the PTN3460
bridge, so Linux still sees eDP.

## 6.3 Supervisor, watchdog and power behaviour (`iod.toml`)

| Key | Default | Meaning |
|---|---|---|
| `mcu_wdt_timeout_s` | 120 | Pushed to the MCU on connect: reset the module if ipc-iod stops kicking (0 = off) |
| `kick_interval_s` | 10 | Kick period; keep it well below the timeout |
| `on_button_short` | `poweroff` | A short front-button press in S0: `poweroff` (clean shutdown) or `ignore` |
| `shutdown_on_power_fail` | true | On the MCU's `vin_low` event, wait `power_fail_grace_s`, then `systemctl poweroff` |
| `power_fail_grace_s` | 5 | Ride-through for short dips |
| `monitor_usb` / `monitor_eth` | true | Log hot-plug and link events to the event store |
| `[mcu_settings]` | from the variant env | Extra MCU keys pushed on every connect: `fan_present`, `vin_low_mv`, `do_safe`, `auto_on` |

`[mcu_settings]` values are applied in MCU RAM after every connect. A setting that must hold
**before Linux boots** has to be saved to the MCU's flash. This applies to `auto_on`, and to
`do_safe` if outputs must be safe from power-up:

```bash
# echo '{"op":"mcu_cfg","key":"auto_on","val":1,"save":true}' | socat - UNIX-CONNECT:/run/ipc/iod.sock
```

**Safe outputs:** `do_safe` is the DO bitmask (bit 0 = DO1) applied when the module leaves
S0 or the watchdog fires. Set it from the plant's safety analysis. The default is all off.

## 6.4 Monitoring thresholds (`sysmond.toml`)

| Key | Default | |
|---|---|---|
| `interval_s` | 5 | Sampling period |
| `metrics_retention_h` / `events_retention_d` | 72 / 30 | SQLite pruning |
| `cpu_temp_warn_c` / `cpu_temp_crit_c` | 90 / 100 | Lower these for sealed cabinets |
| `mem_warn_pct`, `disk_warn_pct` | 92 / 90 | |
| `alert_repeat_s` | 900 | Re-log period for an active alert |

Alerts appear in the host app's **Logs & Events** tab and in
`journalctl -u ipc-sysmond`.

## 6.5 API tokens and certificates

**Add a token** for a second admin or a SCADA integration. Each line holds one SHA-256:

```bash
# T=$(openssl rand -hex 32); printf '%s' "$T" | sha256sum | cut -d' ' -f1 >> /etc/ipc/tokens.sha256; echo "$T"
```

**Revoke a token:** delete its line. This takes effect on the next request.

**Re-issue the TLS certificate**, after an IP change or before it expires (5 years):

```bash
# rm /etc/ipc/tls/agent.*
# ./linux/setup/provision.sh <variant> --mgmt-ip <ip>/24 --ca-dir /media/usb/fleet-ca
# systemctl restart ipc-agentd
```

The host app trusts the fleet CA, not individual certificates, so nothing changes on the
host side.

## 6.6 Managed services

`managed_services` in `agentd.toml` is the allow-list of units that the host app may start,
stop, restart, enable or disable. Add your own application's unit there:

```toml
managed_services = [ "ipc-sysmond.service", …, "plant-hmi.service" ]
```

ipc-agentd runs as root (it installs packages and firmware), so this list is the only gate.
Keep it short. Requests for units not on the list are refused (`404 not a managed service`). The polkit rule
`50-ipc-power.rules` is separate: it only lets the unprivileged ipc-iod (user `ipc`) power
off or reboot the system after a button press or power fail.

## 6.7 Logs

* Persistent journal: `/var/log/journal`, 1 GB / 30 days (`/etc/systemd/journald.conf.d/ipc.conf`).
* System and I/O events: SQLite `/var/lib/ipc/ipc.db`, readable with
  `sqlite3 /var/lib/ipc/ipc.db 'select * from events order by ts_ms desc limit 20'`.
* Remotely: the host app's **Logs & Events** tab, or `GET /api/v1/logs?unit=ipc-iod&lines=200`.

## Checklist

- [ ] mgmt IP recorded in the asset list; plant addressing set
- [ ] NTP source configured
- [ ] Kiosk URL / rotation set for the installation
- [ ] `do_safe`, `auto_on` and the watchdog timeout agreed with the plant and saved to the MCU
- [ ] Extra tokens issued per integration (no shared tokens)
