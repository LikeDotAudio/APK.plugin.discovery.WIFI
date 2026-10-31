# Principles PLUGIN.WIFI keeps

Each rule is pointed at the code that keeps it; where the code bends one, it says so. Ecosystem
rules live in the root: [Doctrine](../../../../../../Documentation/%F0%9F%8F%9BPhilosophy/Doctrine/readme.Doctrine.md),
[Dockers](../../../../../../Documentation/%F0%9F%8F%9BPhilosophy/Dockers/readme.Dockers.md).

← [Philosophy](INDEX.md) · [Repo README](../../README.md)

| Principle | Kept by |
|---|---|
| **Builds from its own repository.** No `../` path, no inherited field; the SDK by tag. | [`SRC/Cargo.toml`](../../SRC/Cargo.toml); CI `.github/workflows/ci.yml`. |
| **Tunables live in `config.ini`**, and only keys a named function reads. | [`SRC/config.ini`](../../SRC/config.ini); `Settings::from_ini` in [`lib.rs`](../../SRC/src/lib.rs); test `a_missing_or_wrong_tunable_is_named_not_guessed`. |
| **Identity is a MAC, never an IP or a name.** A radio is its permanent MAC (`phyN/macaddress`, not the interface's, which can be randomized); a network is its BSSID, never its SSID. | `key_of`, `radio_sighting`, `network_sighting` in [`publish.rs`](../../SRC/src/publish.rs); `RadioView::mac` in [`survey.rs`](../../SRC/src/survey.rs). |
| **Read the kernel, not a tool's output.** nl80211 by hand-rolled generic netlink and sysfs; no `iw`, no `nmcli` parsing, no new crate. | [`netlink.rs`](../../SRC/src/netlink.rs), [`nl80211.rs`](../../SRC/src/nl80211.rs), [`sysfs.rs`](../../SRC/src/sysfs.rs); byte-vector tests in each. |
| **Read freely, change only through the owner, only when asked.** Every change goes to NetworkManager; nothing associates behind its back. A host without it still reports everything and refuses the change verbs by name. | [`nm.rs`](../../SRC/src/nm.rs); `execute` in [`lib.rs`](../../SRC/src/lib.rs). |
| **A secret is never echoed.** A PSK is not in a reply, a log line or a retained message; a retained request is a replay and is ignored. | [`command.rs`](../../SRC/src/command.rs) test `a_bad_command_is_named_and_never_echoes_the_psk`; the `!p.retain` guard in `run_wifi_agent`. |
| **Say what you cannot do.** No NET_ADMIN, no NetworkManager, a down or blocked radio: each is a word in `incoming/detail` and `status`, and the state is `partial`, never a silent empty list. | `ScanMode` in [`survey.rs`](../../SRC/src/survey.rs); `radio_status`, `detail` in [`publish.rs`](../../SRC/src/publish.rs). |
| **Unkept.** Device and network leaves are QoS 0, not retained, restated every `restate_s`; a network that stops beaconing stops being said, and presence's clock says it left. | `say` in `run_wifi_agent`; test `nothing_this_agent_says_about_a_device_is_kept`. |
| **Least privilege, named.** `cap_drop: ALL` plus one, `NET_ADMIN`, for `TRIGGER_SCAN`; root only because polkit refuses a sessionless uid 1000. | [`Docker/docker-compose.yml`](../../Docker/docker-compose.yml) comments. |
| **A self test is a floor.** IE parsing, netlink parsing and the panel's bindings are proven without a broker; nl80211 itself at `Device` depth. | [`self_test.rs`](../../SRC/src/self_test.rs). |
| **A plugin says what it is.** `audio.apk.purpose` labels, read by DockTor. | `labels:` in the compose file. |
