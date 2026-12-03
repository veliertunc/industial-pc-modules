# IPC Fleet Manager (Tauri v2 host app)

Desktop app for Windows / macOS / Linux that manages IPC-7/11/13 units over Ethernet
(HTTPS to `ipc-agentd` on TCP 8443 of each unit's `mgmt0` port).

| Tab | Features |
|---|---|
| Dashboard | device info & versions, CPU / memory / temperature / GPU (incl. GTT for the AI APU), input power from the supervisor, 60-min charts, network & storage |
| I/O & Power | live DI LEDs, DO switching (confirmed), per-port USB power + over-current status, fan curve/manual duty, backlight |
| Logs & Events | system + IO event log (SQLite on device) with source filter, journald viewer by unit/priority, text filter, CSV export |
| Services | start/stop/restart/enable/disable the allow-listed systemd units (daemons, ollama, llama-server, kiosk…) |
| Updates | MCU firmware (MCUboot test-boot + auto-revert), signed software bundles, apt upgrade, Ollama model pulls, reboot, live job logs |
| AI Assistant | streaming chat with the device's local LLM (gpt-oss-120b / 20b via Ollama or llama.cpp), reasoning-effort selector, collapsible reasoning, one-click "analyse device logs" |

Devices are added by IP/hostname or discovered via mDNS (`_ipc-agent._tcp`, Avahi on the
device). Tokens and the fleet CA are stored in `devices.json` in the app config directory and
stay in the Rust side; the webview only ever sees device id/name/address.

## Develop / build

Prerequisites: Rust stable, Node 20+, and the Tauri v2 system dependencies
(Windows: WebView2 + MSVC build tools; Linux: `libwebkit2gtk-4.1-dev` etc.).

```powershell
cd host-app
npm install
npx tauri icon app-icon.png      # generates src-tauri/icons/* (first time only)
npm run tauri dev
npm run tauri build              # installers in src-tauri/target/release/bundle
```

## Security notes
* Prefer **fleet CA** mode: select the `ca.crt` from `linux/packaging/fleet-ca.sh`; the app then
  trusts only that CA for that device. "Insecure" mode is for lab benches and is flagged in the UI.
* DO switching and reboot always ask for confirmation.
