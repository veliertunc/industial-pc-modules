# Wire protocols

## 1. Supervisor MCU ⇄ Linux (`/dev/ipc-mcu`, USB CDC-ACM #0)

Newline-terminated JSON objects (≤ 256 bytes). All values are integers.

### Host → MCU

```json
{"id":7,"cmd":"status"}
{"id":8,"cmd":"version"}
{"id":9,"cmd":"set_do","ch":0,"val":1}
{"id":10,"cmd":"usb_power","port":2,"val":0}
{"id":11,"cmd":"fan","duty":-1}            // -1 = automatic curve, 0..100 = fixed %
{"id":12,"cmd":"backlight","duty":80}
{"id":13,"cmd":"wdt_kick"}
{"id":14,"cmd":"cfg_set","key":"wdt_s","val":60}   // keys: auto_on, wdt_s, do_safe, vin_low_mv, fan_present
{"id":15,"cmd":"cfg_save"}
```

### MCU → host

Responses echo `id`:
```json
{"t":"rsp","id":9,"ok":1}
{"t":"rsp","id":8,"ok":1,"fw":"1.0.0","board":"IPC-13"}
{"t":"rsp","id":99,"ok":0,"err":"bad_ch"}
```
Telemetry (1 Hz):
```json
{"t":"tel","vin_mv":24010,"iin_ma":2150,"t_board_dc":452,"t_inlet_dc":318,
 "fan_rpm":2400,"fan_duty":45,"bl_duty":80,"di":5,"do":1,"usb_en":15,"usb_flt":0,
 "pstate":"S0","wdt_s":60,"uptime_s":81234}
```
`*_dc` are deci-°C. `di`, `do`, `usb_en`, `usb_flt` are bitmasks (bit n = channel n).

Events:
```json
{"t":"evt","kind":"di","ch":3,"val":1}
```
Kinds: `boot`, `di`, `do`, `do_fault`, `usb_fault`, `usb_power`, `btn_short`, `btn_long`,
`vin_low`, `vin_ok`, `wdt_reset`, `pstate`, `overtemp`.

## 2. `ipc-iod` local socket (`/run/ipc/iod.sock`)

One JSON request per line, one JSON response per line (`ipc_proto::iod`):
```json
{"op":"status"}                         → {"ok":true,"data":{"connected":true,"telemetry":{…},"fw":"1.0.0","board":"IPC-13"}}
{"op":"set_do","ch":1,"value":true}     → {"ok":true,"data":null}
{"op":"usb_power","port":0,"on":false}
{"op":"fan","duty":-1}
{"op":"backlight","duty":70}
{"op":"mcu_cfg","key":"wdt_s","val":60,"save":true}
```

## 3. Agent REST API (`https://<device>:8443/api/v1`)

All endpoints require `Authorization: Bearer <token>`. JSON unless noted.

| Method | Path | Description |
|---|---|---|
| GET | `/info` | `DeviceInfo` (hostname, variant, serial, OS, kernel, versions, LLM backends) |
| GET | `/metrics` | latest `MetricsSnapshot` |
| GET | `/metrics/history?minutes=60&step=1` | `[MetricsSnapshot]` |
| GET | `/io` | `IoStatus` (MCU connection, telemetry, firmware) |
| POST | `/io/do` | `{"ch":0,"value":true}` |
| POST | `/io/usb` | `{"port":0,"on":true}` |
| POST | `/io/fan` | `{"duty":-1}` |
| POST | `/io/backlight` | `{"duty":80}` |
| GET | `/events?since_ms=&source=&limit=` | `[Event]` (system + IO logs) |
| GET | `/logs?unit=&lines=&priority=&since_s=` | `[LogEntry]` from journald |
| GET | `/services` | `[ServiceInfo]` for managed units |
| POST | `/services/{name}/{action}` | action ∈ start, stop, restart, enable, disable |
| POST | `/firmware/mcu` | body = raw `zephyr.signed.bin`, header `X-Sha256` optional → `Job` |
| POST | `/software/bundle` | body = `bundle.tar.gz` → `Job` |
| POST | `/software/apt-upgrade` | → `Job` |
| GET | `/jobs`, `/jobs/{id}` | job list / job |
| POST | `/system/reboot` | reboot in 2 s |
| GET | `/llm/backends` | configured backends with health |
| GET | `/llm/models?backend=ollama` | proxied `GET /v1/models` |
| POST | `/llm/chat` | `ChatRequest` → `text/event-stream` (OpenAI chat.completion.chunk) |
| POST | `/llm/pull` | `{"model":"gpt-oss:120b"}` → `Job` (Ollama only) |

### Signed software bundle

```
bundle.tar.gz
├── manifest.json      {"name":"ipc-stack","version":"1.2.0","variants":["ipc-13"],
│                       "payload":[{"file":"ipc-agentd_1.2.0_amd64.deb","sha256":"…","kind":"deb"},
│                                  {"file":"agentd.toml","sha256":"…","kind":"file","dest":"/etc/ipc/agentd.toml","mode":"0640"},
│                                  {"file":"post.sh","sha256":"…","kind":"script"}],
│                       "restart":["ipc-agentd.service"]}
├── manifest.sig       base64(Ed25519(manifest.json bytes))
└── <payload files>
```
Create with `linux/packaging/make_bundle.py`.
