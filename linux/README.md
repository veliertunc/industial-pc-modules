# Linux software for the IPC family

## Daemons (Rust workspace in this folder)

| Crate | Binary | What it does |
|---|---|---|
| `ipc-proto` | – | Shared serde wire types (also used by the Tauri host app) |
| `ipc-common` | – | Config loading, journald logging, SQLite store, sd_notify |
| `ipc-sysmond` | `ipc-sysmond` | System metrics every 5 s from procfs/sysfs → `/run/ipc/metrics.json` + SQLite; threshold alerts (temperature, memory, disk) as events + journal |
| `ipc-iod` | `ipc-iod` | Supervisor-MCU link on `/dev/ipc-mcu` (telemetry, events, commands), host-watchdog kicks, front-button / power-fail shutdown, USB hot-plug and Ethernet carrier logging, Unix-socket API |
| `ipc-agentd` | `ipc-agentd` | HTTPS REST API (8443) for the host app: info/metrics/history/events/journal, IO control, service control, MCU DFU, signed bundles, apt upgrade, reboot, LLM proxy + model pulls |

All three are `Type=notify` services with systemd watchdogs. Logs go to journald with
`SYSLOG_IDENTIFIER=ipc-*`; events (system + IO + audit) land in `/var/lib/ipc/ipc.db`.

```bash
cd linux
cargo build --release          # Linux only (uses libc statvfs, Unix sockets, tokio-serial)
cargo test --workspace
packaging/build.sh             # + .deb packages via cargo-deb
```

## Provisioning a unit

```bash
packaging/fleet-ca.sh ~/fleet-ca                                  # once per fleet (operator PC)
python3 packaging/make_bundle.py keygen --out ~/ipc-keys          # once: update signing key
sudo setup/provision.sh ipc-13 --serial SN0001 --mgmt-ip 192.168.250.21/24 \
     --ca-dir ~/fleet-ca --update-pub ~/ipc-keys/update-ed25519.pub
sudo llm/install-ollama.sh ipc-13
sudo llm/install-llamacpp.sh vulkan                               # optional, IPC-13 AI
```

`provision.sh` installs packages, users, binaries, configs, udev/polkit/avahi files, the device
TLS certificate (fleet-CA signed, SAN = hostname + mgmt IP), an API token (printed once),
systemd-networkd config (`mgmt0` static, `plant0` DHCP, names pinned by PCI path), nftables,
persistent journald, the module hardware watchdog, kernel parameters for the variant, and the
optional touch-panel kiosk.

Variant MCU settings (`fan_present`, `vin_low_mv`) are written to the `[mcu_settings]` table of
`/etc/ipc/iod.toml`, and ipc-iod pushes them to the supervisor after every connect.

## Kernel

`kernel/ipc.config` is a config fragment with everything the carrier needs (NVMe, igc,
CDC-ACM, amdgpu/i915/xe, hwmon, watchdogs, nftables, hardening). `kernel/ipc-rt.config` adds
PREEMPT_RT. `kernel/build-kernel.sh <version> [--rt]` builds Debian kernel packages from
kernel.org stable and reports any fragment line Kconfig dropped. Both fragments were checked
against v6.12.120. See [docs/guides/04-embedded-kernel.md](../docs/guides/04-embedded-kernel.md).

Step-by-step guides for provisioning, configuration, LLM setup and updates are in
[docs/guides/](../docs/guides/README.md).

## Useful commands on the device

```bash
journalctl -u ipc-iod -f                         # MCU link, IO events
sqlite3 /var/lib/ipc/ipc.db "select datetime(ts_ms/1000,'unixepoch'),source,kind,detail from events order by ts_ms desc limit 20"
echo '{"op":"status"}' | socat - UNIX-CONNECT:/run/ipc/iod.sock | jq
curl -sk -H "Authorization: Bearer $TOKEN" https://localhost:8443/api/v1/metrics | jq
```
