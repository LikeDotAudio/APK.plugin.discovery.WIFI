// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `apk-wifi` — every Wi-Fi radio on this host and every network it hears,
//! as its own container (`Plugin-WIFI`). `panels = [wifi]`: each radio
//! presents its own panel at `APK.audio/System/Gui/Panels/wifi-<key>`.

apk_plugin_runner::main!(token = "wifi", lib = apkaudio_wifi, run = [run_wifi_agent], panels = [wifi], manifest = "agent.toml");
