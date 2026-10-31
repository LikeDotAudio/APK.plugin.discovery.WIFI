# Delivery of PLUGIN.WIFI

← [Publishing](INDEX.md) · [Repo README](../../README.md)

| | |
|---|---|
| **Image** | `apk-plugins:local`, built once for every plugin by `PODS/POD.THICK/DISCOVERY.Engine/Docker/Dockerfile` (target `plugins`) |
| **Binary** | `/usr/local/bin/apk-wifi` |
| **Started by** | the engine's `Docker/docker-compose.yml` `include:` list, profile `discovery` |
| **Repository** | its own (private) GitHub repository, a submodule at `PODS/POD.THICK/PLUGINS/PLUGIN.WIFI` |
| **CI** | every push: `LikeDotAudio/APK.plugin.SDK` `plugin-ci.yml` — `cargo test` and `clippy` on `SRC/` alone, the api-shape check, `docker compose config` |

Build and start it on this node:

```sh
docker compose -f 'PODS/POD.THICK/DISCOVERY.Engine/Docker/docker-compose.yml' --profile build build
COMPOSE_PROFILES=discovery docker compose -f 'PODS/POD.THICK/DISCOVERY.Engine/Docker/docker-compose.yml' up -d
```
