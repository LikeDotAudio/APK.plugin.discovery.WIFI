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

## Field names
Device leaves (`SRC/src/publish.rs:30`): `name`, `model`, `device_class`, `status`, `adapter`, `interface`, `interfaces`, `mac`, `iface_mac`, `driver`, `bus`, `hardware_id`, `product`, `mode`, `operstate`, `ssid`, `bssid`, `frequency_mhz`, `channel`, `band`, `width`, `tx_power_dbm`, `signal_dbm`, `signal_avg_dbm`, `tx_bitrate_mbps`, `rx_bitrate_mbps`, `tx_mcs`, `rx_bytes`, `tx_bytes`, `tx_retries`, `tx_failed`, `connected_s`, `inactive_ms`, `bands`, `modes`, `rfkill`, `networks_heard`, `scan`, `host`, `last_online`, `online_since`.

Network leaves (`SRC/src/publish.rs:76`): `bssid`, `ssid`, `hidden`, `frequency_mhz`, `channel`, `band`, `signal_dbm`, `quality_pct`, `seen_ms_ago`, `security`, `akm`, `pairwise`, `group`, `pmf`, `standards`, `wps`, `roaming`, `country`, `beacon_interval_tu`, `capability`, `bss_type`, `oui`, `heard_by`, `associated`, `last_online`, `online_since`.

Every value is text. `last_online` of a heard device holds the shared "online now" word (`presence::ONLINE_NOW`); `online_since` is Unix seconds (`SRC/src/publish.rs:202`). `capability` is `0x` and four hex digits, `bss_type` is `ESS` or `IBSS`, `oui` is the first eight characters of the BSSID (`SRC/src/publish.rs:240`). Only changed leaves are sent between restatements (`SRC/src/lib.rs:331`); a new broker connection restates all (`SRC/src/lib.rs:222`).

## Control payloads and command behaviour
| Contract | Kept at |
|---|---|
| `Control/Scan` and `Control/Disconnect` take any payload; `Control/Radio` takes `on`, `true`, `1`, `enable`, `enabled`, `off`, `false`, `0`, `disable`, `disabled`, and otherwise toggles | `SRC/src/command.rs:52`, `SRC/src/command.rs:84` |
| Answers are sent with QoS 1; a queue of 8 commands; a full queue answers `verb` `?` and `error` `busy: too many commands waiting` | `SRC/src/lib.rs:184`, `SRC/src/lib.rs:197`, `SRC/src/lib.rs:236` |
| `scan` without NetworkManager starts an nl80211 scan on the next pass; `connect`, `disconnect` and `radio` are refused | `SRC/src/lib.rs:146`, `SRC/src/lib.rs:150` |
| `connect` without `psk` activates a saved profile for the SSID; with `psk` (or no profile) it adds one with `key-mgmt` `wpa-psk` | `SRC/src/nm.rs:108`, `SRC/src/nm.rs:125` |
| D-Bus calls: `Version`, `WirelessEnabled`, `GetDeviceByIpIface`, `RequestScan`, `Disconnect`, `ListConnections`, `GetSettings`, `ActivateConnection`, `AddAndActivateConnection` | `SRC/src/nm.rs:44` to `SRC/src/nm.rs:131` |

## Kernel interfaces
| Contract | Kept at |
|---|---|
| nl80211 commands `GET_WIPHY` (split dump), `GET_INTERFACE`, `GET_STATION`, `GET_SCAN`, `TRIGGER_SCAN` (wildcard SSID) | `SRC/src/nl80211.rs:20`, `SRC/src/nl80211.rs:345` to `:375` |
| Netlink reply timeout 5 s | `SRC/src/netlink.rs:40` |
| `class/rfkill/*/{type,name,soft,hard}`, `class/ieee80211/*/{index,macaddress,device}`, `class/net/*/{phy80211,address,operstate}` | `SRC/src/sysfs.rs:76`, `SRC/src/sysfs.rs:93` |
| Host name from `/proc/sys/kernel/hostname` | `SRC/src/lib.rs:88` |

## Container and build
| Contract | Kept at |
|---|---|
| Compose project `apk-audio`, `x-apk-plugin: true`, extends `plugin-host` of `DISCOVERY.Engine/Docker/plugin-base.yml`, command `apk-wifi` | `Docker/docker-compose.yml:13`, `:17`, `:21`, `:35` |
| Labels `audio.apk.raise`, `audio.apk.serves`, `audio.apk.purpose`, `.purpose.what`, `.purpose.why` | `Docker/docker-compose.yml:30` |
| Volumes `apk-audio-logs` (bound to `${APKAUDIO_REPO:-${PWD}}/Documentation/LOGS`) and `apk-audio-mac-lookup-cache` | `Docker/docker-compose.yml:64` |
| Binaries `apk-wifi`, `apk-wifi-list` | `SRC/Cargo.toml:24` |
| `[agent]` `name` `wifi`, `kind` `protocol`; `[config] reads` lists the read keys | `SRC/agent.toml:8`, `SRC/agent.toml:32` |
| CI calls `APK.plugin.SDK` `plugin-ci.yml@sdk-v2.5` | `.github/workflows/ci.yml:5` |

`apk-wifi-list` prints `topic = value` lines on standard output and the detail line on standard error. `--scan` asks for a scan and waits 6 s (`SRC/src/bin/apk-wifi-list.rs:16`).

## Panel template and self test
`gui/wifi/wifi.json` binds 40 `device_state` leaves of the radio leaf set and the `device_control` names `Scan`, `Disconnect`, `Radio`. The self test checks that each bound leaf is published (`SRC/src/self_test.rs:127`).

Self test checks (`SRC/src/self_test.rs:50`): `landing_spots_build`, `config_section_still_names_this_module`, `the_compiled_in_config_parses`, `information_elements_read_security`, `netlink_attributes_round_trip`, `panel_binds_only_published_leaves`, and at device depth `nl80211_answers`.

## Audit coverage
Line-by-line audit of 2026-12-24. Read: `Docker/docker-compose.yml`, `SRC/Cargo.toml`, `SRC/agent.toml`, `SRC/config.ini`, `SRC/gui/manifest.json`, `.github/workflows/ci.yml`, `.gitignore`, all of `SRC/src/` (blank, brace-only, import and whole-line comment lines were filtered out; `#[cfg(test)]` modules were not read). `SRC/gui/wifi/wifi.json` was read by its structure and keys, not line by line. Not read: `README.md`, and the shared runner and contracts crates (other repositories).
