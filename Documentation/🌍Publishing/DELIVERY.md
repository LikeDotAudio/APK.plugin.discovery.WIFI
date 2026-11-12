# Delivery of PLUGIN.WIFI

← [Publishing](INDEX.md) · [Repo README](../../README.md)

| | |
|---|---|
| **Image** | `apk-plugins:local`, built once for every plugin by `PODS/POD.THICK/DISCOVERY.Engine/Docker/Dockerfile` (target `plugins`) |
| **Binaries** | `/usr/local/bin/apk-wifi` (the agent), `/usr/local/bin/apk-wifi-list` (one survey, printed) |
| **Started by** | the engine's `Docker/docker-compose.yml` `include:` list, profile `discovery` |
| **Runs as** | root (`user: "0:0"`) with `cap_drop: ALL` + `NET_ADMIN`, `apparmor:unconfined`, the host's `/run/dbus/system_bus_socket` bind-mounted — see the compose comments for why each |
| **Host needs** | a Wi-Fi radio (none: the plugin lists nothing and says so); NetworkManager for the change verbs |
| **Repository** | its own (private) GitHub repository, a submodule at `PODS/POD.THICK/PLUGINS/PLUGIN.WIFI` |
| **CI** | every push: `LikeDotAudio/APK.plugin.SDK` `plugin-ci.yml` — `cargo test` and `clippy` on `SRC/` alone, the api-shape check, `docker compose config` |

Build and start it on this node:

```sh
docker compose -f 'PODS/POD.THICK/DISCOVERY.Engine/Docker/docker-compose.yml' --profile build build
COMPOSE_PROFILES=discovery docker compose -f 'PODS/POD.THICK/DISCOVERY.Engine/Docker/docker-compose.yml' up -d
```

## Delivered 2026-11-11 – 2026-11-12

From this repository's own commits (the commit message is the record):

- pin sdk-v2.4 (ROAD-3731: contracts 2.4.0 published) (`ddd8eec`)
- ROAD-3731: error/warn prints go through apk_plugin_runner::elog! (2 lines) so they reach System/Log/<token>/<level> (`1e84b95`)

## Releases
- **Released `2.0.0`, tag `v2.0.0`** (2026-11-01, ROAD-3452, the owner's V2) — on `sdk-v2.0` (contracts 2.0.0); every manifest says 2.0.0; GitHub release `v2.0.0`.
