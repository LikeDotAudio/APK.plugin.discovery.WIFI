// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! apkaudio-wifi — every Wi-Fi radio on this host, and every network they hear.
//!
//! Reads: sysfs (radios, rfkill) and nl80211 (wiphys, interfaces, the link,
//! the scan table), by hand-rolled generic netlink. Changes: only through
//! NetworkManager on the host's system bus, and only when asked.
//!
//! ```text
//! src/netlink.rs   generic netlink on libc: frame, attrs, family lookup
//! src/nl80211.rs   the nl80211 numbers and parsers: Phy, Iface, Station, Bss
//! src/ies.rs       802.11 information elements: SSID, RSN/WPA, n/ac/ax/be
//! src/sysfs.rs     /sys/class/ieee80211, /sys/class/net/*/phy80211, rfkill
//! src/survey.rs    one pass: the join, the BSSID merge, the scan's health
//! src/publish.rs   pure: topics, leaves, presence sightings, the detail line
//! src/command.rs   the four verbs and their two doors
//! src/nm.rs        NetworkManager over zbus — the only writer
//! ```
//!
//! THE LOOP. Every `poll_s` one survey; every `scan_s` that survey first asks
//! for a fresh scan. Changed leaves are said at once, every leaf every
//! `restate_s` (nothing is retained). Every radio and network is a presence
//! sighting on every pass, so presence's clock (`presence_inactive_after_s`)
//! is what says a network left.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use apk_plugin_runner::session::Session;
use apk_plugin_runner::unkept::say;
use apkaudio_contracts::presence::Presence;
use rumqttc::{Client, Event, Packet, QoS};

pub mod command;
pub mod ies;
pub mod netlink;
pub mod nl80211;
pub mod nm;
pub mod publish;
pub mod self_test;
pub mod survey;
pub mod sysfs;

use publish::PROTO;

/// The compiled-in config.ini — a self test and the agent read the same text.
pub const CONFIG_INI: &str = include_str!("../config.ini");

/// Every tunable this agent reads, from `[wifi]` in config.ini.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub poll: Duration,
    pub scan: Duration,
    pub restate: Duration,
    pub bss_max_age: Duration,
    pub sysfs_root: PathBuf,
}

impl Settings {
    /// Parse `[wifi]`. A missing or malformed key is named, never guessed.
    pub fn from_ini(text: &str) -> Result<Settings, String> {
        let config = apk_plugin_runner::ini_to_json(text);
        let section = config.get(self_test::MODULE).ok_or_else(|| format!("config.ini has no [{}] section", self_test::MODULE))?;
        let raw = |k: &str| section.get(k).and_then(|v| v.as_str()).map(str::trim).ok_or(format!("config.ini declares no {k}"));
        let secs = |k: &str| -> Result<Duration, String> {
            let v = raw(k)?;
            let n: u64 = v.parse().map_err(|_| format!("{k} = {v} is not whole seconds"))?;
            if n == 0 {
                return Err(format!("{k} = 0 would spin"));
            }
            Ok(Duration::from_secs(n))
        };
        let (poll, scan, restate, bss_max_age) = (secs("poll_s")?, secs("scan_s")?, secs("restate_s")?, secs("bss_max_age_s")?);
        let sysfs_root = std::env::var("APK_SYSFS_ROOT").ok().filter(|s| !s.is_empty()).map(Ok).unwrap_or_else(|| raw("sysfs_root").map(str::to_string))?;
        Ok(Settings { poll, scan, restate, bss_max_age, sysfs_root: PathBuf::from(sysfs_root) })
    }

    pub fn load() -> Result<Settings, String> {
        Self::from_ini(CONFIG_INI)
    }
}

/// The machine's name.
pub fn host_name() -> String {
    std::fs::read_to_string("/proc/sys/kernel/hostname").map(|s| s.trim().to_string()).ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "unknown".into())
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn incoming(leaf: &str) -> (String, bool) {
    apkaudio_contracts::baremetal_io::module_incoming(PROTO, leaf).expect("a contract-declared incoming leaf")
}

fn outgoing(leaf: &str) -> String {
    apkaudio_contracts::baremetal_io::module_outgoing(PROTO, leaf).expect("a contract-declared outgoing leaf").0
}

fn control_filter() -> String {
    format!("{}/+/{}/+", apkaudio_contracts::topics::protocols(PROTO, &["Device"]).expect("segments"), apkaudio_contracts::topics::DEVICE_CONTROL_LEAF)
}

/// `…/Device/{key}/Control/{Verb}` → `(key, Verb)`.
fn control_parts(topic: &str) -> Option<(String, String)> {
    let parts: Vec<&str> = topic.rsplitn(4, '/').collect();
    (parts.len() == 4 && parts[1] == apkaudio_contracts::topics::DEVICE_CONTROL_LEAF).then(|| (parts[2].to_string(), parts[0].to_string()))
}

/// The agent's state in the contract's words: `partial` when it cannot scan
/// on its own or cannot change anything, `listening` when it can do both.
fn state_publications(snap: &survey::Snapshot, nm: &str) -> Vec<(String, Vec<u8>, bool)> {
    let detail = publish::detail(snap, nm);
    let whole = snap.problems.is_empty() && snap.scan == Some(survey::ScanMode::Active) && nm.starts_with("present");
    let report = if whole {
        apkaudio_contracts::agent_state::AgentReport::listening(PROTO, &detail)
    } else {
        apkaudio_contracts::agent_state::AgentReport::partial(PROTO, &detail)
    };
    let ifaces: Vec<String> = snap.radios.iter().map(|r| r.name()).filter(|n| !n.is_empty()).collect();
    match report.map(|r| r.on(ifaces)).and_then(|r| r.publications()) {
        Ok(p) => p,
        Err(e) => {
            apk_plugin_runner::elog!(warn, "⚠️  [{PROTO}] agent state not publishable: {e:?}");
            Vec::new()
        }
    }
}

/// Run one command against NetworkManager (or, for a scan without it, the
/// main loop's nl80211 trigger).
fn execute(cmd: &command::Command, targets: &[command::Target], scan_now: &AtomicBool) -> (Option<String>, Result<String, String>) {
    let target = match command::resolve(cmd.radio.as_deref(), targets) {
        Ok(t) => t.clone(),
        Err(e) => return (cmd.radio.clone(), Err(e)),
    };
    let label = Some(target.mac.clone());
    let manager = nm::Manager::connect();
    let iface = target.iface.clone();
    let need_iface = || iface.clone().ok_or(format!("{} has no interface to act on", target.phy));
    let outcome = match (&cmd.verb, manager) {
        (command::Verb::Scan, Ok(m)) => need_iface().and_then(|i| m.request_scan(&i)).map(|()| "NetworkManager is scanning".into()),
        (command::Verb::Scan, Err(why)) => {
            scan_now.store(true, Ordering::Relaxed);
            Ok(format!("nl80211 scan on the next pass (NetworkManager: {why})"))
        }
        (_, Err(why)) => Err(format!("refused: changing the radio needs NetworkManager — {why}")),
        (command::Verb::Disconnect, Ok(m)) => need_iface().and_then(|i| m.disconnect(&i)).map(|()| "disconnected".into()),
        (command::Verb::Connect { ssid, psk }, Ok(m)) => {
            need_iface().and_then(|i| m.connect_to(&i, ssid, psk.as_deref())).map(|active| format!("activating {ssid:?} ({active})"))
        }
        (command::Verb::Radio(want), Ok(m)) => {
            let on = match want {
                Some(b) => Ok(*b),
                None => m.wireless_enabled().map(|now| !now),
            };
            on.and_then(|on| m.set_wireless(on).map(|()| format!("Wi-Fi radios {} (NetworkManager WirelessEnabled)", if on { "on" } else { "off" })))
        }
    };
    (label, outcome)
}

/// The blocking agent loop, run on its own thread by the runner.
pub fn run_wifi_agent(mqtt_host: &str, mqtt_port: u16) {
    let settings = match Settings::load() {
        Ok(s) => s,
        Err(why) => {
            apk_plugin_runner::elog!(error, "🛑 [WIFI] {why}");
            apk_plugin_runner::loopback::fatal(format!("config.ini: {why}"));
            return;
        }
    };
    let host = host_name();
    let (client, mut connection) = Session::new(PROTO, "agent").to(mqtt_host, mqtt_port).capacity(256).connect();

    let targets: Arc<Mutex<Vec<command::Target>>> = Arc::default();
    let scan_now = Arc::new(AtomicBool::new(true));
    let fresh = Arc::new(AtomicBool::new(false));

    // Commands: one worker, so a slow NetworkManager never stalls the session.
    let (requests, inbox) = std::sync::mpsc::sync_channel::<command::Command>(8);
    {
        let (client, targets, scan_now) = (client.clone(), targets.clone(), scan_now.clone());
        std::thread::spawn(move || {
            for cmd in inbox {
                let snapshot = targets.lock().map(|t| t.clone()).unwrap_or_default();
                let (radio, outcome) = execute(&cmd, &snapshot, &scan_now);
                match &outcome {
                    Ok(d) => println!("🛠️  [WIFI] {} {}: {d}", cmd.verb.word(), radio.as_deref().unwrap_or("?")),
                    Err(e) => println!("⛔ [WIFI] {} {}: {e}", cmd.verb.word(), radio.as_deref().unwrap_or("?")),
                }
                let doc = command::answer(cmd.id.as_deref(), cmd.verb.word(), radio.as_deref(), &outcome);
                let (topic, retain) = incoming(apkaudio_contracts::baremetal_io::LEAF_RESULT);
                apk_plugin_runner::loopback::published(client.try_publish(topic, QoS::AtLeastOnce, retain, doc.to_string()).is_ok());
            }
        });
    }

    // The session thread: subscribe on every connect; route requests.
    {
        let (client, fresh) = (client.clone(), fresh.clone());
        std::thread::spawn(move || {
            let mut backoff = apkaudio_contracts::broker_backoff::Backoff::new();
            let refuse = |client: &Client, id: Option<String>, why: String| {
                let doc = command::answer(id.as_deref(), "?", None, &Err(why));
                let (topic, retain) = incoming(apkaudio_contracts::baremetal_io::LEAF_RESULT);
                apk_plugin_runner::loopback::published(client.try_publish(topic, QoS::AtLeastOnce, retain, doc.to_string()).is_ok());
            };
            for event in connection.iter() {
                let Some(event) = apkaudio_contracts::broker_backoff::step(PROTO, &mut backoff, event, |e| {
                    matches!(e, rumqttc::ConnectionError::ConnectionRefused(_))
                }) else {
                    continue;
                };
                match event {
                    Event::Incoming(Packet::ConnAck(_)) => {
                        let _ = client.try_subscribe(outgoing("command"), QoS::AtLeastOnce);
                        let _ = client.try_subscribe(control_filter(), QoS::AtLeastOnce);
                        fresh.store(true, Ordering::Relaxed);
                    }
                    // A retained request is a replay, never an order.
                    Event::Incoming(Packet::Publish(p)) if !p.retain => {
                        let parsed = if p.topic == outgoing("command") {
                            command::parse(&p.payload)
                        } else if let Some((key, verb)) = control_parts(&p.topic) {
                            command::parse_control(&key, &verb, &p.payload).map_err(|e| (None, e))
                        } else {
                            continue;
                        };
                        match parsed {
                            Ok(cmd) => {
                                if requests.try_send(cmd).is_err() {
                                    refuse(&client, None, "busy: too many commands waiting".into());
                                }
                            }
                            Err((id, why)) => refuse(&client, id, why),
                        }
                    }
                    _ => {}
                }
            }
        });
    }

    println!("📶 [WIFI] surveying {} every {:?}, scanning every {:?}; broker {mqtt_host}:{mqtt_port}", settings.sysfs_root.display(), settings.poll, settings.scan);
    let mut nl: Option<nl80211::Nl80211> = None;
    let mut said: HashMap<String, String> = HashMap::new();
    let mut arrived = Presence::new();
    let mut last_scan: Option<Instant> = None;
    let mut last_restate = Instant::now();
    let mut last_state: Vec<(String, Vec<u8>, bool)> = Vec::new();
    let mut last_scan_mode: Option<survey::ScanMode> = None;
    let mut nm_word = String::new();
    let mut nm_checked: Option<Instant> = None;
    let mut known: HashMap<String, String> = HashMap::new(); // key → MAC, for departures
    let max_age_ms = settings.bss_max_age.as_millis().min(u32::MAX as u128) as u32;

    loop {
        apk_plugin_runner::tick();
        let trigger = scan_now.swap(false, Ordering::Relaxed) || last_scan.is_none_or(|t| t.elapsed() >= settings.scan);
        if trigger {
            last_scan = Some(Instant::now());
        }
        let mut snap = survey::survey(&settings.sysfs_root, &mut nl, trigger, max_age_ms);
        // A pass that did not trigger keeps the last trigger's verdict.
        match &snap.scan {
            Some(m) => last_scan_mode = Some(m.clone()),
            None => snap.scan = last_scan_mode.clone(),
        }
        if nm_checked.is_none_or(|t| t.elapsed() >= settings.restate) {
            nm_checked = Some(Instant::now());
            nm_word = match nm::Manager::connect() {
                Ok(m) => format!("present {}", m.version),
                Err(why) => format!("absent ({why})"),
            };
        }

        if let Ok(mut t) = targets.lock() {
            *t = snap
                .radios
                .iter()
                .map(|r| command::Target { key: publish::key_of(&r.mac()), mac: r.mac(), phy: r.sys.phy.clone(), iface: r.iface.as_ref().map(|i| i.name.clone()) })
                .collect();
        }

        let restate = fresh.swap(false, Ordering::Relaxed) || last_restate.elapsed() >= settings.restate;
        if restate {
            last_restate = Instant::now();
        }
        let now = now_secs();
        let mut fields = Vec::new();
        let mut present: HashMap<String, String> = HashMap::new();
        let scan_word = snap.scan.as_ref().map(|m| m.word()).unwrap_or_default();
        for r in &snap.radios {
            let mac = r.mac();
            if mac.is_empty() {
                continue;
            }
            let key = publish::key_of(&mac);
            let these = publish::radio_fields(r, &scan_word, &host, arrived.since(&key, now));
            apk_plugin_runner::presence::seen(&publish::radio_sighting(r, &these), Some(&publish::radio_prefix(&key)));
            fields.extend(these);
            present.insert(key, mac);
        }
        for n in &snap.networks {
            let key = publish::key_of(&n.bssid);
            let these = publish::network_fields(n, arrived.since(&key, now));
            apk_plugin_runner::presence::seen(&publish::network_sighting(n, &these), Some(&publish::network_prefix(&key)));
            fields.extend(these);
            present.insert(key, n.bssid.clone());
        }
        // Whatever left: unsaid, its arrival forgotten. Presence's own clock
        // marks it offline; a radio that leaves sysfs is said gone at once.
        for (key, mac) in &known {
            if !present.contains_key(key) {
                arrived.forget(key);
                let prefix_r = format!("{}/", publish::radio_prefix(key));
                let was_radio = said.keys().any(|t| t.starts_with(&prefix_r));
                said.retain(|t, _| !t.contains(&format!("/{key}/")));
                if was_radio {
                    apk_plugin_runner::presence::gone(&publish::gone_id(mac));
                    println!("   👋 [WIFI] radio {mac} left");
                }
            }
        }
        known = present;
        for (topic, value) in fields {
            if restate || said.get(&topic) != Some(&value) {
                say(&client, topic.clone(), value.clone().into_bytes());
                said.insert(topic, value);
            }
        }

        let state = state_publications(&snap, &nm_word);
        if restate || state != last_state {
            for (topic, payload, retain) in &state {
                apk_plugin_runner::loopback::published(client.try_publish(topic.clone(), QoS::AtLeastOnce, *retain, payload.clone()).is_ok());
            }
            if state != last_state {
                println!("📶 [WIFI] {}", publish::detail(&snap, &nm_word));
            }
            last_state = state;
        }
        std::thread::sleep(settings.poll);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The manifest the binary compiles in parses, declares the loopback port
    /// and lists every key of config.ini's [wifi] as read (ROAD-3478).
    #[test]
    fn the_compiled_in_manifest_parses_and_reads_every_config_key() {
        let manifest = apkaudio_contracts::embedded_manifest!().expect("agent.toml parses");
        assert_eq!(manifest.name, "wifi");
        assert_eq!(manifest.telemetry_port, 8223);
        let config = apk_plugin_runner::ini_to_json(include_str!("../config.ini"));
        let keys: Vec<&str> = config["wifi"].as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(manifest.unread_config_keys(keys), Some(0), "a [wifi] key nothing reads");
    }

    #[test]
    fn the_compiled_in_config_parses() {
        let s = Settings::from_ini(CONFIG_INI).unwrap();
        assert_eq!(s.poll, Duration::from_secs(5));
        assert_eq!(s.scan, Duration::from_secs(30));
        assert_eq!(s.restate, Duration::from_secs(30));
    }

    #[test]
    fn a_missing_or_wrong_tunable_is_named_not_guessed() {
        assert!(Settings::from_ini("[wifi]\nscan_s = 30\n").unwrap_err().contains("poll_s"));
        let bad = CONFIG_INI.replace("poll_s = 5", "poll_s = soon");
        assert!(Settings::from_ini(&bad).unwrap_err().contains("poll_s"));
        let zero = CONFIG_INI.replace("scan_s = 30", "scan_s = 0");
        assert!(Settings::from_ini(&zero).is_err());
    }

    #[test]
    fn a_panel_press_topic_splits_into_key_and_verb() {
        let t = format!("{}/wifi_aa/Control/Scan", apkaudio_contracts::topics::protocols(PROTO, &["Device"]).unwrap());
        assert_eq!(control_parts(&t), Some(("wifi_aa".into(), "Scan".into())));
        assert_eq!(control_parts("a/b"), None);
        assert!(control_filter().ends_with("/wifi/Device/+/Control/+"));
    }

    #[test]
    fn nothing_this_agent_says_about_a_device_is_kept() {
        // Device and network leaves go through unkept::say only; the one
        // retained write is the agent's own state, from the contract.
        let src = include_str!("lib.rs");
        let call = format!("{}::{}(", "unkept", "say");
        assert!(src.contains("use apk_plugin_runner::unkept::say;") || src.contains(&call));
        for f in [include_str!("publish.rs"), include_str!("survey.rs")] {
            assert!(!f.contains(&format!(".{}(", "publish")));
        }
    }
}
