# Contracts — PLUGIN.WIFI

Token `wifi`. Root `APK.audio/System/Protocols/wifi`.

## Topics written
| Topic | Retained | Kept at |
|---|---|---|
| `Device/<key>/<field>` (41 fields) | no | `SRC/src/publish.rs:30` |
| `Network/<key>/<field>` (26 fields) | no | `SRC/src/publish.rs:76` |
| `incoming/state`, `incoming/detail`, `Agent/state` | yes | `SRC/src/lib.rs:115` |
| `incoming/result` | no | `SRC/src/command.rs:121` |
| `APK.audio/Discovery/wifi/<deviceId>` (presence) | yes | `SRC/src/publish.rs:301`, `SRC/src/publish.rs:315` |
| `APK.audio/System/Gui/Panels/wifi-<key>` | yes | `SRC/src/bin/apk-wifi.rs` |

`<key>` is the sanitized device id of the permanent MAC or the BSSID (`SRC/src/publish.rs:106`). The runner adds `config`, `status`, `incoming/api`, self test and telemetry.

## Topics read
| Topic | Kept at |
|---|---|
| `outgoing/command` | `SRC/src/lib.rs:220` |
| `Device/+/Control/{Scan,Disconnect,Radio}` | `SRC/src/lib.rs:103` |

A retained request is ignored (`SRC/src/lib.rs:225`).

## Command and answer
| Field | Meaning | Kept at |
|---|---|---|
| `id` | echoed back | `SRC/src/command.rs:61` |
| `verb` | `scan`, `connect`, `disconnect`, `radio` | `SRC/src/command.rs:25` |
| `radio` | MAC, key, interface or phy; optional with one radio | `SRC/src/command.rs:105` |
| `ssid`, `psk` | for `connect` | `SRC/src/command.rs:61` |
| `on` | boolean or `on`/`off`/`1`/`0`; absent toggles | `SRC/src/command.rs:52` |
| answer | `id`, `verb`, `radio`, `ok`, `detail` or `error` | `SRC/src/command.rs:121` |

## Values
| Leaf | Values | Kept at |
|---|---|---|
| `status` | `hard-blocked`, `soft-blocked`, `no interface`, `connected`, `down`, `disconnected`, or the interface type | `SRC/src/publish.rs:127` |
| `quality_pct` | 0 at -100 dBm, 100 at -50 dBm | `SRC/src/publish.rs:210` |
| `security` | from the AKM suites | `SRC/src/ies.rs:211` |
| `scan` | active, cached (why), unavailable (why) | `SRC/src/survey.rs:33` |
| absent value | `-` | `SRC/src/publish.rs:118` |

## Configuration
`SRC/config.ini` `[wifi]`, compiled in and published: `raise`, `poll_s`, `scan_s`, `restate_s`, `bss_max_age_s`, `sysfs_root`, `presence_protocols`, `presence_inactive_after_s`, `panels_expire_after_s` (`SRC/src/lib.rs:64`). A missing or zero value is an error that names the key.

| Environment | Effect | Kept at |
|---|---|---|
| `APK_SYSFS_ROOT` | replaces `sysfs_root` | `SRC/src/lib.rs:77` |
| `APK_TELEMETRY_PORT` | moves or disables (0) port 8223 | `SRC/agent.toml` |

## Command line
`apk-wifi-list [--scan]` prints the leaves of one survey and exits. Exit code 2 means a bad config (`SRC/src/bin/apk-wifi-list.rs:8`).

## Ports, container and kernel
- 127.0.0.1:8223 `GET /status`, `GET /telemetry` (`SRC/agent.toml`).
- Container `Plugin-WIFI`: host network, user `0:0`, `NET_ADMIN` only, `apparmor:unconfined`, bind `/run/dbus/system_bus_socket`, profile `discovery` (`Docker/docker-compose.yml`).
- Kernel: nl80211 over generic netlink (`SRC/src/netlink.rs:181`), sysfs `/sys/class/ieee80211`, `/sys/class/net`, `/sys/class/rfkill` (`SRC/src/sysfs.rs`).
- NetworkManager D-Bus: `org.freedesktop.NetworkManager` (`SRC/src/nm.rs:26`).

## External standards
IEEE 802.11 information elements (RSN, WPA, HT, VHT, HE, EHT, 802.11k/r/v); Linux nl80211; NetworkManager D-Bus API.

## Shared contracts
`apkaudio-contracts` and `apk-plugin-runner`, tag `sdk-v2.5`. Presence records carry `extra.wifiRadio` or `extra.wifiNetwork` (`SRC/src/publish.rs:266`, `SRC/src/publish.rs:284`).

## Panel manifest

`gui/manifest.json` declares the family `wifi`: `tab` `9_WiFi`, `tree` `7_Device_Consoles`, `device_depth` 1 and `bim.part` `protocol/wifi`. Only radios get a panel. The template is `gui/wifi/wifi.json`.

## Log lines and problem records (shared runner)

| Topic | Direction | Retained | Content | Kept by (engine tree) |
|---|---|---|---|---|
| `APK.audio/System/Log/wifi/{level}` | publish | no | contract `LogLine`: every line the runner or `elog!` prints | `DISCOVERY.Engine/SRC/RUNNER/src/report.rs:5`, `:273` |
| `APK.audio/System/Problems/wifi/{key}` | publish, clear | yes | contract `ProblemRecord`: raised while a fault lasts | `DISCOVERY.Engine/SRC/RUNNER/src/report.rs:177`, `:185` |

## Names in the source that are not contracts

The source holds these names. Each one is not a contract, for the reason given.

| Name | File and line | Why |
|---|---|---|
| `APK.audio/System/Protocols/wifi/Device/wifi_aa_bb_cc_00_11_22` | `SRC/src/publish.rs:376` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/<protocol>/Device/<device path>` |
