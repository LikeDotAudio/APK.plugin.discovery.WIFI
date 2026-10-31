# Architecture of PLUGIN.WIFI

← [Manual and Artifacts](INDEX.md) · [Repo README](../../README.md)

| Part | File | What |
|---|---|---|
| Entry point | `SRC/src/bin/apk-wifi.rs` | `apk_plugin_runner::main!(…, panels = [wifi])` — the runner owns the session, last will, `config`, `incoming/api`, self test, health file and the radio panels. |
| List tool | `SRC/src/bin/apk-wifi-list.rs` | One survey printed as the leaves the agent would say; `--scan` triggers first. No broker. |
| Agent | `SRC/src/lib.rs` `run_wifi_agent` | The loop: a survey every `poll_s`, a scan trigger every `scan_s`, changed leaves at once and all every `restate_s`, presence on every pass, agent state on change. A session thread routes commands to one worker thread. |
| Generic netlink | `SRC/src/netlink.rs` | `NETLINK_GENERIC` socket on libc, `nlmsghdr`/`genlmsghdr` framing, attribute reader/writer, `CTRL_CMD_GETFAMILY`; 5 s receive timeout. |
| nl80211 | `SRC/src/nl80211.rs` | `GET_WIPHY` (split dump: bands, modes), `GET_INTERFACE`, `GET_STATION`, `GET_SCAN`, `TRIGGER_SCAN`; frequency → channel/band. |
| Information elements | `SRC/src/ies.rs` | SSID/hidden, DS channel, country, RSN and WPA suites, PMF, HT/VHT/HE/EHT, WPS, 802.11k/r/v; the security word from the AKMs. |
| sysfs | `SRC/src/sysfs.rs` | `/sys/class/ieee80211/phy*` (permanent MAC, driver, bus, PCI/USB id), `class/net/*/phy80211`, `class/rfkill` (wlan). |
| Survey | `SRC/src/survey.rs` | The join radio ↔ phy ↔ interface ↔ link ↔ BSS table, the BSSID merge across radios, the age cut, `ScanMode`. |
| Publisher | `SRC/src/publish.rs` | Pure: `RADIO_KEYS`, `NETWORK_KEYS`, sightings, the detail line. |
| Commands | `SRC/src/command.rs` | The four verbs, the two doors (`outgoing/command`, panel `Control/*`), radio resolution, the answer. |
| NetworkManager | `SRC/src/nm.rs` | zbus blocking: `GetDeviceByIpIface`, `RequestScan`, `Disconnect`, `WirelessEnabled`, saved-profile lookup, `ActivateConnection` / `AddAndActivateConnection`. |
| Panel | `SRC/gui/manifest.json`, `SRC/gui/wifi/wifi.json` | One console per radio (`device_depth: 1`), with Scan/Disconnect/Radio buttons. |
| Settings | `SRC/config.ini` `[wifi]` | `poll_s`, `scan_s`, `restate_s`, `bss_max_age_s`, `sysfs_root`, presence and panel keys. |
| Self test | `SRC/src/self_test.rs` | Own: mailbox, config, IE vector, netlink vector, panel bindings. Device: nl80211 answers. |
| Container | `Docker/docker-compose.yml` | `extends: plugin-host`, profile `discovery`, user 0:0, `NET_ADMIN`, the system-bus socket. |

## Bus

Token `wifi`: `APK.audio/System/Protocols/wifi/…` — `Device/<radio>/<field>`, `Network/<bssid>/<field>`,
`outgoing/command` → `incoming/result`, `Device/<radio>/Control/<Verb>`, `incoming/state|detail`.
The whole table is in the [README](../../README.md#on-the-bus).

## One pass

```text
sysfs radios ─┐
GET_WIPHY ────┼─ join ─ RadioView[] ── radio_fields ─┐
GET_INTERFACE ┘    │                                  ├─ changed? / restate? ─ unkept::say
GET_STATION ───────┤                                  │
GET_SCAN ──────────┴─ BSSID merge ─ NetworkView[] ── network_fields ─┘
                                   └─ presence::seen (radio + BSSID) ─ APK.audio/Discovery/wifi/…
TRIGGER_SCAN (every scan_s, NET_ADMIN) → results land in a later pass
```
