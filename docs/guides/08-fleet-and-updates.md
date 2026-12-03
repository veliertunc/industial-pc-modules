# 8. Fleet management and updates

The **IPC Fleet Manager** host app (`host-app/`, Tauri v2) manages any number of units over
the management network (HTTPS to TCP 8443 on each unit's `mgmt0`).

## 8.1 Install the host app

Build the installers (Windows `.msi`/`.exe`, macOS `.dmg`, Linux `.deb`/`.AppImage`):

```powershell
cd host-app
npm install
npm run tauri build          # installers in src-tauri/target/release/bundle/
```

For development, run `npm run tauri dev`. The admin PC needs an interface on the management
network, for example `192.168.250.2/24`.

## 8.2 Add units

* **Discover:** the Devices panel lists units that announce `_ipc-agent._tcp` over mDNS.
  This works on the same L2 segment only.
* **Add manually:** enter the name, host (IP or `ipc-xxx.local`), port 8443, and the
  **token** printed by `provision.sh`. For the CA certificate, pick the fleet `ca.crt`.
* **Insecure mode** skips certificate checks. It exists for lab benches with self-signed
  units only, and the UI flags it.

Tokens and CA PEMs are stored in `devices.json` in the app's config directory
(`%APPDATA%\io.ipcmodules.fleet\` on Windows). They stay on the Rust side, so the web UI
never sees them. Protect that directory like a password store.

## 8.3 Day-to-day

| Task | Where |
|---|---|
| Health at a glance (CPU, memory, temperatures, GPU/GTT, input power, network, disks) | Dashboard |
| Toggle a DO, power-cycle a USB port, fan, backlight | I/O & Power (DO changes ask for confirmation) |
| Find out what happened | Logs & Events: events (system + I/O), journald per unit, CSV export |
| Restart a daemon, switch Ollama ↔ llama.cpp | Services |
| Ask the unit's LLM | AI Assistant |

## 8.4 Updates

Every update runs as a **job** on the unit. The Updates tab shows the live log, and the
same data is available from `GET /api/v1/jobs/{id}`.

### a) Supervisor firmware

Use **Updates → MCU firmware** with `zephyr.signed.bin`. The flow is upload → test → reset →
wait → confirm. A bad image reverts automatically ([guide 3](03-supervisor-firmware.md)
§3.5).

### b) Signed software bundles: the standard way to ship anything

A bundle is a `tar.gz` that contains:

* `manifest.json`: name, version, target variants, payload SHA-256 hashes, services to
  restart;
* `manifest.sig`: an Ed25519 signature over the manifest;
* the payloads: `.deb` files, plain files with a target path and mode, and an optional
  post-install script.

The unit verifies the signature with `/etc/ipc/update-ed25519.pub`, then checks every
payload hash and the variant, **before** it installs anything.

```bash
$ cd linux && ./packaging/build.sh                                  # new daemon .debs
$ python packaging/make_bundle.py build --key ~/keys/update-ed25519.key \
    --name ipc-stack --version 1.3.0 --variant ipc-7 --variant ipc-11 --variant ipc-13 \
    --deb target/debian/ipc-agentd_1.3.0-1_amd64.deb \
    --deb target/debian/ipc-iod_1.3.0-1_amd64.deb \
    --deb target/debian/ipc-sysmond_1.3.0-1_amd64.deb \
    --restart ipc-iod.service --restart ipc-sysmond.service --restart ipc-agentd.service \
    --out ipc-stack-1.3.0.tar.gz
```

Then use **Updates → Software bundle** and pick the file. Typical bundles:

| Bundle | Contents |
|---|---|
| `ipc-stack` | Daemon `.deb`s (above) |
| `ipc-kernel` | `linux-image`/`linux-headers` `.deb`s + `--script post-install.sh` running `update-grub` ([guide 4](04-embedded-kernel.md)) |
| `ipc-config` | `--file agentd.toml:/etc/ipc/agentd.toml:0644` etc., with `--restart` |
| `plant-app` | Your application's `.deb` + unit file |

Restarting `ipc-agentd` itself is safe: the job finishes before the restart, and the app
reconnects.

### c) OS packages

**Updates → apt upgrade** runs `apt-get update && apt-get -y upgrade` as a job. Hold the
kernel and any pinned packages first (`apt-mark hold`). Use this on units with internet or
mirror access only; air-gapped plants should ship `.deb`s in bundles instead.

### d) Models

**Updates → Pull model** runs `ollama pull <tag>` as a job ([guide 7](07-local-llm.md)).

## 8.5 Release flow (recommended)

1. Bump the versions: `firmware/supervisor/VERSION`, the crate versions in
   `linux/Cargo.toml`, and `host-app/package.json` + `src-tauri/tauri.conf.json`.
2. CI builds the firmware (`west build --sysbuild`), the daemons (`packaging/build.sh`) and
   the host app installers.
3. Sign: MCU images with the offline MCU key, bundles with the offline update key. Never
   keep either key on the CI runner unprotected; use an HSM or a manual signing step.
4. Roll out to **one pilot unit per variant**, watch it for 24 h (dashboard and events),
   then roll out to the rest.
5. Keep the previous bundle and firmware so you can roll back by installing the older
   version.

## 8.6 Scripting against the API

Everything in the app is a REST call ([`docs/protocol.md`](../protocol.md)). For example, to
read the input power of every unit:

```bash
$ for ip in 192.168.250.{21..40}; do
    curl -s --cacert ca.crt -H "Authorization: Bearer $TOKEN" https://$ip:8443/api/v1/io \
      | jq -r --arg ip "$ip" '"\($ip) \(.telemetry.vin_mv) mV \(.telemetry.iin_ma) mA"'
  done
```

Issue a separate token per integration ([guide 6](06-device-configuration.md) §6.5).

## Checklist

- [ ] Host app installed on the admin PC(s); fleet CA selected per device
- [ ] All units added; no device left in insecure mode outside the lab
- [ ] Bundle signing key offline; pilot-first rollout agreed
- [ ] Previous firmware and bundles archived for rollback
