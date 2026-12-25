# APK:plugin:WIFI

Every Wi-Fi radio on this host, and every network those radios hear, on the MQTT bus. It reads
the kernel directly (sysfs and nl80211 over hand-rolled generic netlink), and makes changes only
through NetworkManager, only when asked: scan, connect, disconnect, radio on/off.

**Wiki:** [Documentation/README.md](Documentation/README.md) — principles, architecture, delivery.

| | |
|---|---|
| **Recipe** | `Docker/docker-compose.yml` — no Dockerfile: it runs a binary from the shared plugin image built by `PODS/POD.THICK/DISCOVERY.Engine/Docker/Dockerfile`, extending `plugin-host` in `DISCOVERY.Engine/Docker/plugin-base.yml` |
| **Source** | `SRC/` — crate `apkaudio-wifi`, a member of the `DISCOVERY.Engine/SRC` workspace (as `members/PLUGIN.WIFI`) that also builds from this repository alone; bins `apk-wifi` (`main!(token = "wifi", run = [run_wifi_agent], panels = [wifi])`) and `apk-wifi-list` (one survey, printed, no broker) |
| **Container** | `Plugin-WIFI`, command `apk-wifi`, **user 0:0**, `apparmor:unconfined`, the host's `/run/dbus/system_bus_socket` bound in (NetworkManager); `/sys` is the host's already — why each, in the compose file |
| **Profile** | `discovery` |
| **Network** | host (nl80211 is per network namespace) |
| **Capability** | `NET_ADMIN`, to trigger a fresh scan (`cap_drop: ALL` from the base); without it the kernel's cached scan is read and `detail` says so |
| **Talks to** | the broker; the kernel (nl80211, sysfs); NetworkManager on the host system bus (commands only) |
| **Bus token** | `wifi` |
| **CI** | `.github/workflows/ci.yml` → `LikeDotAudio/APK.plugin.SDK` `plugin-ci.yml@sdk-v2.5` (cargo test + clippy alone, api shape, compose config) |

**Documents**: [Manual](Documentation/%F0%9F%A7%A9Manual%20and%20Artifacts/MANUAL.md) · [Contracts](Documentation/%F0%9F%A4%9DStandards%20and%20Protocols/CONTRACTS.md) · [Character](Documentation/%F0%9F%8F%9BPhilosophy/CHARACTER.md) · [Ideas](Documentation/%F0%9F%92%A1Notes%20and%20Ideas/DEVELOPMENT-IDEAS.md)

**Documents**: [Manual](Documentation/%F0%9F%A7%A9Manual%20and%20Artifacts/MANUAL.md) · [Contracts](Documentation/%F0%9F%A4%9DStandards%20and%20Protocols/CONTRACTS.md) · [Character](Documentation/%F0%9F%8F%9BPhilosophy/CHARACTER.md) · [Ideas](Documentation/%F0%9F%92%A1Notes%20and%20Ideas/DEVELOPMENT-IDEAS.md)

## On the bus

Root `APK.audio/System/Protocols/wifi`:

| Topic | Retained | What |
|---|---|---|
| `Device/<key>/<field>` | no, restated every `restate_s`, changes at once | one per **radio**: `<key>` is the D2 identity of its permanent MAC (`phyN/macaddress`), e.g. `wifi_dc_56_7b_2d_ac_c9`. Fields: `src/publish.rs` `RADIO_KEYS` — identity (phy, driver, bus, PCI/USB id, MACs), interface (mode, operstate, tx power), link (ssid, bssid, frequency, channel, band, width, signal, signal avg, tx/rx bitrate, MCS), traffic (bytes, retries, failures, inactive, connected time), capability (bands, modes), rfkill soft/hard, `networks_heard`, `scan`, `status` (`connected`, `disconnected`, `down`, `soft-blocked`, `hard-blocked`, `no interface`, or the interface type), `last_online` (`-1`), `online_since` |
| `Network/<key>/<field>` | no, as above | one per **BSSID** heard, merged across radios (strongest hearing wins, every hearer in `heard_by`). Fields: `NETWORK_KEYS` — bssid, ssid, hidden, frequency, channel, band, signal, quality %, seen ms ago, `security` (`Open`, `WEP`, `WPA`, `WPA2-Personal`, `WPA3-Personal`, `WPA2/WPA3-Personal`, `WPA2-Enterprise`, `WPA3-Enterprise`, `OWE`, read off the AKM suites), akm, pairwise, group, pmf, standards (`n, ac, ax, be`), wps, roaming (`k, r, v`), country, beacon interval, capability, ESS/IBSS, OUI, associated |
| `incoming/state`, `Agent/state` | yes | `listening` when it can both scan on its own and change things, `partial` otherwise; `unavailable` is the runner's last will |
| `incoming/detail` | yes | the health line: radios, connected, networks heard, `scan active` / `scan cached (why)` / `scan unavailable (why)`, `NetworkManager present <version>` / `absent (why)`, and any nl80211 error |
| `outgoing/command` | no | `{"id","verb":"scan"\|"connect"\|"disconnect"\|"radio","radio":"<MAC\|key\|iface\|phyN>","ssid","psk","on"}`; `radio` is optional when there is one radio. Retained requests are ignored |
| `Device/<key>/Control/{Scan,Disconnect,Radio}` | no | the panel's buttons; `Radio` takes `on`/`off`/`1`/`0`, anything else toggles |
| `incoming/result` | no | `{"id","verb","radio","ok","detail"\|"error"}`. A PSK is never echoed or logged |
| `config`, `status`, `incoming/api`, self test, telemetry | the runner's | as every plugin |
| `APK.audio/System/Gui/Panels/wifi-<key>` | yes | one panel per radio (`SRC/gui/wifi/wifi.json`), kept by the runner's panel book |
| `APK.audio/Discovery/wifi/<deviceId>` | yes | presence (`lastOnline`/`lastOffline`/`lastDiscovered`) for every radio and every BSSID; offline after `presence_inactive_after_s` unheard |

## What needs what

| Want | Needs | Without it |
|---|---|---|
| radios, rfkill, links, cached scan table | nothing (unprivileged nl80211 GETs, sysfs) | — |
| a fresh scan every `scan_s` | `CAP_NET_ADMIN` (nl80211 `TRIGGER_SCAN`) | reads whatever NetworkManager or wpa_supplicant last scanned; `detail` says `scan cached (no CAP_NET_ADMIN …)` |
| `scan` command | NetworkManager (`RequestScan`), else the nl80211 trigger | — |
| `connect`, `disconnect`, `radio` | NetworkManager on the system bus, as root (polkit) | refused on `incoming/result` with the reason |

A radio that is rfkill-blocked or whose interface is down still hears nothing: the kernel refuses
the scan (`ENETDOWN`) and the table is empty. `status` says which.

## Try it

```sh
cd PODS/POD.THICK/DISCOVERY.Engine/SRC
cargo test -p apkaudio-wifi
cargo run -q -p apkaudio-wifi --bin apk-wifi-list            # the leaves it would say, no broker
sudo "$(cargo metadata --format-version 1 --no-deps | jq -r .target_directory)/debug/apk-wifi-list" --scan   # a fresh scan first
mosquitto_pub -t APK.audio/System/Protocols/wifi/outgoing/command -m '{"id":"1","verb":"connect","ssid":"Bench","psk":"…"}'
mosquitto_sub -v -t APK.audio/System/Protocols/wifi/incoming/result
```

---

*© 2026 — Written & Maintained by Anthony P. Kuzub. MIT Licence.*

<!-- wiki:smoke -->
**Smoke test** — ✅ PASS 2/2 since 2026-10-31 12:49 EDT — [results](Documentation/%F0%9F%A7%A9Manual%20and%20Artifacts/SMOKE.md)
<!-- /wiki:smoke -->
