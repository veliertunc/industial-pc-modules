# 5. OS install and provisioning

This guide takes a unit from a blank NVMe drive to a managed device that the host app can
reach. The target OS is **Debian 12** or **Ubuntu 24.04 LTS** (x86_64, server install,
no desktop).

## 5.1 One-time fleet setup (on an offline admin machine)

```bash
$ linux/packaging/fleet-ca.sh ./fleet-ca "ACME Plant 1 IPC fleet"      # ca.crt + ca.key (keep ca.key offline)
$ pip install cryptography
$ python linux/packaging/make_bundle.py keygen --out ./keys            # update-ed25519.key/.pub
```

| Secret | Lives | Used for |
|---|---|---|
| `fleet-ca/ca.key` | Offline / vault | Signing each unit's TLS certificate at provisioning |
| `fleet-ca/ca.crt` | Host app, every admin PC | Verifying units over HTTPS |
| `keys/update-ed25519.key` | Offline / HSM / CI secret | Signing update bundles |
| `keys/update-ed25519.pub` | Every unit (`/etc/ipc/`) | Verifying bundles |
| MCU `ipc-mcu.pem` | Offline | Signing supervisor firmware ([guide 3](03-supervisor-firmware.md)) |

## 5.2 Build the daemons

On a Linux x86_64 build host (or in CI):

```bash
$ cd linux && ./packaging/build.sh        # cargo test + release build + .deb packages
$ ls target/release/ipc-{sysmond,iod,agentd}
```

## 5.3 Install the OS

1. Boot the installer from USB.
2. Partition the NVMe:

| Partition | Size | FS | Mount |
|---|---|---|---|
| ESP | 512 MB | vfat | `/boot/efi` |
| root | 64 GB (IPC-7/11) / 128 GB (IPC-13) | ext4 | `/` |
| var | rest | ext4 | `/var` (journal, SQLite, Ollama models in `/var/lib/ollama`) |

   A separate `/var` keeps a full disk (model downloads, logs) from breaking the root
   filesystem.
3. Choose a minimal install: SSH server only. Create an admin user, and leave the
   hostname as `ipc-<serial>` or similar.
4. On IPC-13 AI, reserve space: gpt-oss-120b is ≈ 65 GB per copy, and gpt-oss-20b
   ≈ 13 GB.
5. Install the IPC kernel if you use option B/C ([guide 4](04-embedded-kernel.md)).

## 5.4 Provision

Copy the repository (or just `linux/`) and the built binaries to the unit, then run:

```bash
# ./linux/setup/provision.sh ipc-13 \
      --serial SN2026-000123 \
      --mgmt-ip 192.168.250.23/24 \
      --ca-dir /media/usb/fleet-ca \
      --update-pub /media/usb/keys/update-ed25519.pub \
      --bin-dir ./linux/target/release
```

| Option | Default | Notes |
|---|---|---|
| `--serial` | DMI product serial, else the hostname | Shown in the host app; part of the TLS subject |
| `--mgmt-ip` | `192.168.250.10/24` | Static address on the **MGMT** port (mgmt0). Give every unit its own address |
| `--mgmt-gw` | none | Only if the management network is routed |
| `--ca-dir` | none → self-signed | Needs `ca.key` present; remove the USB stick afterwards |
| `--update-pub` | none | Without it, signed bundles are rejected |
| `--kiosk-url` / `--no-kiosk` | `http://127.0.0.1:8080` | Local touch UI on the panel (cage + Chromium) |

What `provision.sh` does (it is idempotent, so you can re-run it after changes):

* installs packages: nftables, avahi, chrony, smartmontools, lm-sensors, cage/Chromium,
  mcumgr;
* creates the `ipc` system user (in `dialout`), `/etc/ipc`, `/var/lib/ipc` and `/run/ipc`;
* installs `ipc-sysmond`, `ipc-iod` and `ipc-agentd` with their systemd units, the udev
  rules (`/dev/ipc-mcu*`), the polkit rule and the avahi service;
* writes `/etc/ipc/device.toml` (variant, serial, display), adds the `[mcu_settings]`
  table to `iod.toml` (fan, power-fail threshold), and creates the API token;
* creates the TLS key and certificate (signed by the fleet CA when `--ca-dir` is given);
* configures the network: **mgmt0** gets the static IP, **plant0** uses DHCP, and nftables
  allows 22/8443/mDNS on mgmt0 only;
* sets up persistent journald (1 GB, 30 days), the systemd hardware watchdog, and the
  variant kernel command line;
* sets up the kiosk and enables all services.

At the end it prints the **TLS fingerprint** and the **API token, once**. Record both in
the host app straight away ([guide 8](08-fleet-and-updates.md)). Only the SHA-256 hash of
the token is stored on the unit.

## 5.5 Port naming: pin MGMT and PLANT to the right sockets

`linux/setup/network/10-mgmt0.link` and `11-plant0.link` match the i226 controllers by PCI
path. The defaults (`pci-0000:01:00.0`, `…02:00.0`) depend on the module. Check them on the
first unit of each module type:

```bash
$ for i in /sys/class/net/*; do n=${i##*/}; echo "$n $(udevadm info -q property $i | grep ^ID_PATH=)"; done
```

Write the paths into the variant env, so that every later unit is provisioned correctly:

```bash
# linux/setup/variants/ipc-13.env
MGMT_PCI_PATH=pci-0000:03:00.0
PLANT_PCI_PATH=pci-0000:04:00.0
```

Re-run `provision.sh` and reboot. Then plug a cable into the socket labelled **MGMT** and
confirm that `ip -br link` shows `mgmt0 UP`.

## 5.6 Verify

```bash
$ systemctl --no-pager status ipc-sysmond ipc-iod ipc-agentd
$ journalctl -u ipc-iod -b | grep -E 'connected to supervisor|MCU identified|MCU setting applied'
$ curl -s --cacert ca.crt -H "Authorization: Bearer $TOKEN" https://192.168.250.23:8443/api/v1/info | jq .
$ avahi-browse -rt _ipc-agent._tcp               # from another Linux host on the mgmt network
$ sudo nft list ruleset | grep -A3 mgmt0
```

## 5.7 Cloning many units

Provision one golden unit, then image its disk (for example with Clonezilla). On every
clone, before it joins the network:

```bash
# rm -f /etc/ipc/tls/agent.* /etc/ipc/tokens.sha256 /etc/machine-id /var/lib/dbus/machine-id
# systemd-machine-id-setup
# hostnamectl set-hostname ipc-<serial>
# ./linux/setup/provision.sh <variant> --serial <serial> --mgmt-ip <unique>/24 --ca-dir …
```

Cloned TLS keys or tokens would let one compromised unit impersonate the others, so never
skip this step.

## Checklist

- [ ] Fleet CA and update key exist; private halves stored offline
- [ ] OS installed with a separate `/var`; IPC kernel installed (if used)
- [ ] `provision.sh` completed; fingerprint and token recorded
- [ ] mgmt0/plant0 mapped to the correct physical sockets
- [ ] §5.6 checks pass; the unit appears in the host app's discovery list
