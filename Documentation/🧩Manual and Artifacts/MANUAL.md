# PLUGIN.WIFI (apk-wifi) — operator manual

## Purpose
`apk-wifi` puts every Wi-Fi radio of this host on the MQTT bus. It also publishes every network that the radios hear. It can scan, connect, disconnect and switch the radios when you ask.

## Before you start
- A broker must run.
- The host must use the Linux kernel with `nl80211`.
- NetworkManager is necessary for connect, disconnect and radio commands.
- You must build the plugin image from the Discovery Engine.

WARNING: The `radio` command switches all Wi-Fi radios of the host. `disconnect` stops the link. If you use Wi-Fi to reach this host, you can lose access.

CAUTION: A `connect` command carries the password in clear text on the bus. Use a trusted broker.

## Install and start
1. Open a shell at the root of APK.audio.
2. Run `COMPOSE_PROFILES=discovery docker compose -f PODS/POD.THICK/PLUGINS/PLUGIN.WIFI/Docker/docker-compose.yml up -d`.
3. Read the retained topic `APK.audio/System/Protocols/wifi/incoming/state`.
4. Make sure that it says `listening` or `partial`.

## How to operate
See the radios and networks:
1. Subscribe to `APK.audio/System/Protocols/wifi/Device/#`.
2. Subscribe to `APK.audio/System/Protocols/wifi/Network/#`.
3. Open the panel of one radio in the desktop.

Send a command:
1. Publish JSON to `APK.audio/System/Protocols/wifi/outgoing/command`.
2. Do not set the retain flag.
3. Read the answer on `incoming/result`.

| Command | JSON |
|---|---|
| Scan | `{"id":"1","verb":"scan"}` |
| Connect | `{"id":"2","verb":"connect","ssid":"Bench","psk":"<password>"}` |
| Disconnect | `{"id":"3","verb":"disconnect"}` |
| Radios off | `{"id":"4","verb":"radio","on":false}` |

Add `"radio"` with a MAC, key, interface or phy name when the host has more than one radio.

To print one survey without a broker, run `cargo run -q -p apkaudio-wifi --bin apk-wifi-list` in the engine workspace. This command reads only. Add `--scan` to ask for a fresh scan first.

## The screen
Each radio has its own panel. The panel has the blocks Radio, Interface, Link, Traffic, Survey and Controls. The Controls block has the buttons Scan, Disconnect and Radio.

![The blocks of the shipped radio panel and the published leaf names](../%F0%9F%93%B8Shots/PLUGIN.WIFI-panel-and-leaves.png)

The picture lists the contents of `SRC/gui/wifi/wifi.json` and `SRC/src/publish.rs`. It is not the rendered panel.

## Troubleshooting
| Problem | Cause | Action |
|---|---|---|
| State is `partial` | No fresh scan or no NetworkManager | Read `incoming/detail` |
| `scan cached (no CAP_NET_ADMIN ...)` | The capability is absent | Add `NET_ADMIN` as in the compose file |
| `NetworkManager absent` | The system bus socket is not mounted | Check the bind of `/run/dbus/system_bus_socket` |
| No networks heard | The radio is blocked or down | Read `status` and `rfkill` |
| `busy: too many commands waiting` | More than 8 commands wait | Wait and send the command again |
| `2 radios here; name one ...` | No `radio` field | Add the `radio` field |

## Limits
- With a password, the plugin makes a WPA pre-shared key profile. It does not set up enterprise (802.1X) login.
- With a password, the plugin adds a new NetworkManager profile each time.
- The plugin scans only interfaces of type station.
- A network is offline after 180 seconds without a sighting.
