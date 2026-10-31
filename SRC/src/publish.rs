// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The publisher — pure. A [`Snapshot`] becomes topic/value pairs and
//! presence sightings; nothing here holds a client.
//!
//! ```text
//! APK.audio/System/Protocols/wifi/Device/{radio}/{key}      one per RADIO_KEYS entry — this host's radios
//! APK.audio/System/Protocols/wifi/Network/{bssid}/{key}     one per NETWORK_KEYS entry — every BSS heard
//! ```
//!
//! Radios sit under `Device/` because that is where the runner's panel book
//! looks (`device_depth: 1`, `gui/wifi/wifi.json` binds RADIO_KEYS); networks
//! sit under `Network/` so a floor of a hundred access points does not raise
//! a hundred panels. Both are QoS 0, not retained, restated every pass: a
//! network that stops beaconing simply stops being said, and presence marks
//! it offline after `presence_inactive_after_s`.

use crate::survey::{NetworkView, RadioView, Snapshot};
use crate::{ies, nl80211};
use apkaudio_contracts::device_publish::Sighting;
use apkaudio_contracts::device_record::{DeviceRecordExtra, DeviceRecordExtraWifiNetwork, DeviceRecordExtraWifiRadio, DeviceRecordStatus};
use apkaudio_contracts::identity::device_id_for;
use apkaudio_contracts::presence;
use apkaudio_contracts::topics::{self, sanitize_segment};

/// The protocol token.
pub const PROTO: &str = "wifi";

/// Every leaf of one radio, in the panel's order.
pub const RADIO_KEYS: [&str; 41] = [
    "name",
    "model",
    "device_class",
    "status",
    "adapter",
    "interface",
    "interfaces",
    "mac",
    "iface_mac",
    "driver",
    "bus",
    "hardware_id",
    "product",
    "mode",
    "operstate",
    "ssid",
    "bssid",
    "frequency_mhz",
    "channel",
    "band",
    "width",
    "tx_power_dbm",
    "signal_dbm",
    "signal_avg_dbm",
    "tx_bitrate_mbps",
    "rx_bitrate_mbps",
    "tx_mcs",
    "rx_bytes",
    "tx_bytes",
    "tx_retries",
    "tx_failed",
    "connected_s",
    "inactive_ms",
    "bands",
    "modes",
    "rfkill",
    "networks_heard",
    "scan",
    "host",
    // `-1` while the radio is present — see `apkaudio_contracts::presence`.
    "last_online",
    "online_since",
];

/// Every leaf of one heard network.
pub const NETWORK_KEYS: [&str; 26] = [
    "bssid",
    "ssid",
    "hidden",
    "frequency_mhz",
    "channel",
    "band",
    "signal_dbm",
    "quality_pct",
    "seen_ms_ago",
    "security",
    "akm",
    "pairwise",
    "group",
    "pmf",
    "standards",
    "wps",
    "roaming",
    "country",
    "beacon_interval_tu",
    "capability",
    "bss_type",
    "oui",
    "heard_by",
    "associated",
    "last_online",
    "online_since",
];

/// The D2 identity of a MAC as one legal topic level.
pub fn key_of(mac: &str) -> String {
    sanitize_segment(&device_id_for(PROTO, Some(mac), None, None, None))
}

pub fn radio_prefix(key: &str) -> String {
    topics::protocols(PROTO, &["Device", key]).expect("`wifi`, `Device` and a sanitized key are segments")
}

pub fn network_prefix(key: &str) -> String {
    topics::protocols(PROTO, &["Network", key]).expect("`wifi`, `Network` and a sanitized key are segments")
}

fn opt<T: ToString>(v: Option<T>) -> String {
    v.map(|x| x.to_string()).unwrap_or_else(|| "-".into())
}

fn list(v: &[&str]) -> String {
    if v.is_empty() { "-".into() } else { v.join(", ") }
}

/// What a person calls the radio's state, worst first.
pub fn radio_status(r: &RadioView) -> &'static str {
    if r.sys.rfkill.iter().any(|s| s.hard) {
        return "hard-blocked";
    }
    if r.sys.rfkill.iter().any(|s| s.soft) {
        return "soft-blocked";
    }
    match &r.iface {
        None => "no interface",
        Some(_) if r.associated_bssid.is_some() => "connected",
        Some(i) if i.iftype == "station" => {
            let up = r.sys.interfaces.iter().find(|s| s.name == i.name).map(|s| s.operstate.as_str());
            if up == Some("down") { "down" } else { "disconnected" }
        }
        Some(i) => i.iftype,
    }
}

/// `mt7925e 14c3:7925` — driver and hardware id; the same words go to
/// presence, so the runner's retained `model` and this leaf agree.
pub fn radio_model(r: &RadioView) -> String {
    let m = [r.sys.driver.as_str(), r.sys.hardware_id.as_str()].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" ");
    if m.is_empty() { "Wi-Fi radio".into() } else { m }
}

/// One radio's leaves, in [`RADIO_KEYS`] order.
pub fn radio_fields(r: &RadioView, scan: &str, host: &str, online_since: u64) -> Vec<(String, String)> {
    let mac = r.mac();
    let i = r.iface.as_ref();
    let l = r.link.as_ref();
    let freq = i.and_then(|i| i.freq_mhz);
    let values: [String; 41] = [
        format!("{host} {}", if r.name().is_empty() { r.sys.phy.clone() } else { r.name() }),
        radio_model(r),
        "Wi-Fi Radio".into(),
        radio_status(r).into(),
        r.sys.phy.clone(),
        opt(i.map(|i| i.name.clone())),
        if r.ifaces.is_empty() { "-".into() } else { r.ifaces.iter().map(|i| format!("{} ({})", i.name, i.iftype)).collect::<Vec<_>>().join(", ") },
        mac,
        opt(i.and_then(|i| i.mac).map(|m| nl80211::mac_text(&m))),
        opt((!r.sys.driver.is_empty()).then(|| r.sys.driver.clone())),
        opt((!r.sys.bus.is_empty()).then(|| r.sys.bus.clone())),
        opt((!r.sys.hardware_id.is_empty()).then(|| r.sys.hardware_id.clone())),
        opt((!r.sys.product.is_empty()).then(|| r.sys.product.clone())),
        opt(i.map(|i| i.iftype)),
        opt(i.and_then(|i| r.sys.interfaces.iter().find(|s| s.name == i.name)).map(|s| s.operstate.clone())),
        opt(i.and_then(|i| i.ssid.clone())),
        opt(r.associated_bssid.clone()),
        opt(freq),
        opt(freq.and_then(nl80211::channel_of)),
        opt(freq.map(nl80211::band_of)),
        opt(i.and_then(|i| i.width)),
        opt(i.and_then(|i| i.tx_power_dbm)),
        opt(l.and_then(|l| l.signal_dbm)),
        opt(l.and_then(|l| l.signal_avg_dbm)),
        opt(l.and_then(|l| l.tx_bitrate_mbps)),
        opt(l.and_then(|l| l.rx_bitrate_mbps)),
        opt(l.and_then(|l| l.tx_mcs)),
        opt(l.and_then(|l| l.rx_bytes)),
        opt(l.and_then(|l| l.tx_bytes)),
        opt(l.and_then(|l| l.tx_retries)),
        opt(l.and_then(|l| l.tx_failed)),
        opt(l.and_then(|l| l.connected_s)),
        opt(l.and_then(|l| l.inactive_ms)),
        list(r.phy.as_ref().map(|p| p.bands.as_slice()).unwrap_or(&[])),
        list(r.phy.as_ref().map(|p| p.modes.as_slice()).unwrap_or(&[])),
        if r.sys.rfkill.is_empty() {
            "-".into()
        } else {
            r.sys.rfkill.iter().map(|s| format!("{} soft={} hard={}", s.name, u8::from(s.soft), u8::from(s.hard))).collect::<Vec<_>>().join("; ")
        },
        r.heard.to_string(),
        scan.to_string(),
        host.to_string(),
        presence::ONLINE_NOW.to_string(),
        online_since.to_string(),
    ];
    let prefix = radio_prefix(&key_of(&r.mac()));
    RADIO_KEYS.iter().zip(values).map(|(k, v)| (format!("{prefix}/{k}"), v)).collect()
}

/// 0–100 from dBm, the NetworkManager way: -100 dBm is 0, -50 is 100.
pub fn quality_pct(dbm: f64) -> u8 {
    (2.0 * (dbm + 100.0)).clamp(0.0, 100.0) as u8
}

/// One network's leaves, in [`NETWORK_KEYS`] order.
pub fn network_fields(n: &NetworkView, online_since: u64) -> Vec<(String, String)> {
    let b = &n.beacon;
    let freq = n.bss.freq_mhz;
    let rsn = b.rsn.as_ref().or(b.wpa.as_ref());
    let cap = n.bss.capability;
    let values: [String; 26] = [
        n.bssid.clone(),
        b.ssid.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| "-".into()),
        b.hidden.to_string(),
        opt(freq),
        opt(freq.and_then(nl80211::channel_of).or(b.channel.map(u32::from))),
        opt(freq.map(nl80211::band_of)),
        opt(n.bss.signal_dbm),
        opt(n.bss.signal_dbm.map(quality_pct)),
        opt(n.bss.seen_ms_ago),
        ies::security(b, cap),
        list(rsn.map(|s| s.akm.as_slice()).unwrap_or(&[])),
        list(rsn.map(|s| s.pairwise.as_slice()).unwrap_or(&[])),
        opt(rsn.and_then(|s| s.group)),
        opt(b.rsn.as_ref().and_then(|s| s.pmf)),
        list(&b.standards),
        b.wps.to_string(),
        list(&b.roaming),
        opt(b.country.clone()),
        opt(n.bss.beacon_interval),
        format!("0x{cap:04x}"),
        if cap & ies::CAP_IBSS != 0 { "IBSS".into() } else { "ESS".into() },
        n.bssid.get(..8).unwrap_or("-").to_string(),
        n.heard_by.join(", "),
        n.associated.to_string(),
        presence::ONLINE_NOW.to_string(),
        online_since.to_string(),
    ];
    let prefix = network_prefix(&key_of(&n.bssid));
    NETWORK_KEYS.iter().zip(values).map(|(k, v)| (format!("{prefix}/{k}"), v)).collect()
}

/// The value of the leaf named `leaf` (the last topic segment) in a field
/// list — so a record's extra carries exactly what the private leaf says.
fn leaf(fields: &[(String, String)], leaf: &str) -> Option<String> {
    fields.iter().find(|(t, _)| t.rsplit('/').next() == Some(leaf)).map(|(_, v)| v.clone())
}

/// The topic segment a field list is filed under (`…/{Device|Network}/{key}/{field}`).
fn filed_under(fields: &[(String, String)]) -> String {
    fields.first().and_then(|(t, _)| t.rsplit('/').nth(1)).unwrap_or_default().to_string()
}

/// A radio's `extra.wifiRadio` (ROAD-3437 step 3), from its own leaves —
/// signal, bitrates, counters and `networks_heard` left out so the record
/// does not tick every pass.
pub fn radio_extra(fields: &[(String, String)]) -> DeviceRecordExtraWifiRadio {
    let get = |k: &str| leaf(fields, k);
    DeviceRecordExtraWifiRadio {
        key: filed_under(fields),
        name: get("name"),
        interface: get("interface"),
        mac: get("mac"),
        status: get("status"),
        ssid: get("ssid"),
        bssid: get("bssid"),
        channel: get("channel"),
        band: get("band"),
        driver: get("driver"),
    }
}

/// A network's `extra.wifiNetwork`, from its own leaves — signal, quality and
/// `seen_ms_ago` left out.
pub fn network_extra(fields: &[(String, String)]) -> DeviceRecordExtraWifiNetwork {
    let get = |k: &str| leaf(fields, k);
    DeviceRecordExtraWifiNetwork {
        key: filed_under(fields),
        ssid: get("ssid"),
        bssid: get("bssid"),
        channel: get("channel"),
        band: get("band"),
        security: get("security"),
        standards: get("standards"),
        oui: get("oui"),
        heard_by: get("heard_by"),
    }
}

/// A radio as presence: identity is the permanent MAC. `fields` are the
/// radio's leaves this pass ([`radio_fields`]); the record's extra is them.
pub fn radio_sighting(r: &RadioView, fields: &[(String, String)]) -> Sighting {
    let mac = r.mac();
    Sighting::new(PROTO, &mac)
        .class("Wi-Fi Radio")
        .made_by(&r.sys.driver, &radio_model(r))
        .serial(&mac)
        .notes(&format!("{} {}", r.sys.phy, r.name()))
        .status(DeviceRecordStatus::Identified)
        .extra(DeviceRecordExtra { wifi_radio: Some(radio_extra(fields)), ..Default::default() })
}

/// A heard network as presence: identity is the BSSID. Discovered, not
/// identified — a beacon is a claim, not a confirmation. Notes carry nothing
/// that moves per pass (no signal): the record's fingerprint includes them.
pub fn network_sighting(n: &NetworkView, fields: &[(String, String)]) -> Sighting {
    let ssid = n.beacon.ssid.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| "(hidden)".into());
    Sighting::new(PROTO, &n.bssid)
        .class("Wi-Fi Access Point")
        .made_by("", &ssid)
        .serial(&n.bssid)
        .notes(&format!("{} ch {} {}", ies::security(&n.beacon, n.bss.capability), opt(n.bss.freq_mhz.and_then(nl80211::channel_of)), n.heard_by.join(",")))
        .status(DeviceRecordStatus::Discovered)
        .extra(DeviceRecordExtra { wifi_network: Some(network_extra(fields)), ..Default::default() })
}

/// The presence id of a MAC that has gone.
pub fn gone_id(mac: &str) -> String {
    Sighting::new(PROTO, "").serial(mac).device_id()
}

/// The one-line health of a pass, for the agent's `detail`.
pub fn detail(s: &Snapshot, nm: &str) -> String {
    let connected = s.radios.iter().filter(|r| r.associated_bssid.is_some()).count();
    let mut d = format!(
        "{} radio(s), {} connected, {} network(s) heard; scan {}; NetworkManager {nm}",
        s.radios.len(),
        connected,
        s.networks.len(),
        s.scan.as_ref().map(|m| m.word()).unwrap_or_else(|| "not yet asked".into())
    );
    if !s.problems.is_empty() {
        d.push_str("; ");
        d.push_str(&s.problems.join("; "));
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nl80211::{Bss, Iface, Station};
    use crate::sysfs::{NetIface, Radio, Rfkill};

    fn radio() -> RadioView {
        RadioView {
            sys: Radio {
                phy: "phy0".into(),
                mac: "aa:bb:cc:00:11:22".into(),
                driver: "iwlwifi".into(),
                hardware_id: "8086:2723".into(),
                interfaces: vec![NetIface { name: "wlan0".into(), mac: "aa:bb:cc:00:11:22".into(), operstate: "up".into() }],
                ..Radio::default()
            },
            iface: Some(Iface { ifindex: 3, name: "wlan0".into(), iftype: "station", freq_mhz: Some(5180), ssid: Some("Bench".into()), ..Iface::default() }),
            link: Some(Station { signal_dbm: Some(-55), ..Station::default() }),
            associated_bssid: Some("10:20:30:40:50:60".into()),
            ..RadioView::default()
        }
    }

    #[test]
    fn every_radio_key_is_said_once_under_the_radio_identity() {
        let f = radio_fields(&radio(), "active", "bench", 7);
        assert_eq!(f.len(), RADIO_KEYS.len());
        let get = |k: &str| f.iter().find(|(t, _)| t.ends_with(&format!("/{k}"))).map(|(_, v)| v.as_str()).unwrap();
        assert!(f[0].0.starts_with("APK.audio/System/Protocols/wifi/Device/wifi_aa_bb_cc_00_11_22/"), "{}", f[0].0);
        assert_eq!(get("status"), "connected");
        assert_eq!(get("channel"), "36");
        assert_eq!(get("band"), "5 GHz");
        assert_eq!(get("signal_dbm"), "-55");
        assert_eq!(get("last_online"), "-1");
        assert_eq!(get("model"), "iwlwifi 8086:2723");
    }

    #[test]
    fn a_blocked_radio_says_blocked_before_anything_else() {
        let mut r = radio();
        r.sys.rfkill = vec![Rfkill { name: "phy0".into(), soft: true, ..Rfkill::default() }];
        assert_eq!(radio_status(&r), "soft-blocked");
        r.sys.rfkill[0].hard = true;
        assert_eq!(radio_status(&r), "hard-blocked");
    }

    #[test]
    fn a_network_is_keyed_by_its_bssid_and_reads_its_security() {
        let ies = [0u8, 5, b'B', b'e', b'n', b'c', b'h', 48, 20, 1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 2, 0, 0];
        let n = NetworkView {
            bssid: "10:20:30:40:50:60".into(),
            bss: Bss { bssid: [0x10, 0x20, 0x30, 0x40, 0x50, 0x60], freq_mhz: Some(2412), signal_dbm: Some(-60.0), capability: 0x11, ies: ies.to_vec(), ..Bss::default() },
            beacon: ies::parse(&ies),
            heard_by: vec!["aa:bb:cc:00:11:22".into()],
            associated: true,
        };
        let f = network_fields(&n, 1);
        assert_eq!(f.len(), NETWORK_KEYS.len());
        let get = |k: &str| f.iter().find(|(t, _)| t.ends_with(&format!("/{k}"))).map(|(_, v)| v.as_str()).unwrap();
        assert!(f[0].0.contains("/wifi/Network/wifi_10_20_30_40_50_60/"));
        assert_eq!(get("ssid"), "Bench");
        assert_eq!(get("security"), "WPA2-Personal");
        assert_eq!(get("channel"), "1");
        assert_eq!(get("quality_pct"), "80");
        assert_eq!(get("oui"), "10:20:30");
        assert_eq!(get("bss_type"), "ESS");
        let s = network_sighting(&n, &f);
        assert_eq!(s.device_id(), gone_id("10:20:30:40:50:60"));
    }

    /// ROAD-3437 step 3: the record's extra is the private leaves verbatim,
    /// keyed by the segment the private tree files the thing under, and
    /// nothing in it (or in the notes) moves with the signal.
    #[test]
    fn the_record_extra_is_the_leaves_verbatim_and_still_with_the_signal() {
        let v = |f: &[(String, String)], k: &str| f.iter().find(|(t, _)| t.ends_with(&format!("/{k}"))).map(|(_, v)| v.clone());
        let rf = radio_fields(&radio(), "active", "bench", 7);
        let s = radio_sighting(&radio(), &rf);
        let x = s.extra.as_ref().and_then(|e| e.wifi_radio.clone()).expect("wifiRadio");
        assert_eq!(rf[0].0, format!("{}/name", radio_prefix(&x.key)));
        assert_eq!(x.key, key_of("aa:bb:cc:00:11:22"));
        for (got, k) in [
            (&x.name, "name"), (&x.interface, "interface"), (&x.mac, "mac"), (&x.status, "status"), (&x.ssid, "ssid"),
            (&x.bssid, "bssid"), (&x.channel, "channel"), (&x.band, "band"), (&x.driver, "driver"),
        ] {
            assert_eq!(got, &v(&rf, k), "wifiRadio.{k}");
        }
        assert_eq!((x.status.as_deref(), x.bssid.as_deref(), x.channel.as_deref()), (Some("connected"), Some("10:20:30:40:50:60"), Some("36")));
        let mut louder = radio();
        louder.link = Some(Station { signal_dbm: Some(-40), ..Station::default() });
        let lf = radio_fields(&louder, "active", "bench", 7);
        assert_eq!(serde_json::to_value(&radio_sighting(&louder, &lf).extra).unwrap(), serde_json::to_value(&s.extra).unwrap());

        let ies = [0u8, 5, b'B', b'e', b'n', b'c', b'h'];
        let mut n = NetworkView {
            bssid: "10:20:30:40:50:60".into(),
            bss: Bss { bssid: [0x10, 0x20, 0x30, 0x40, 0x50, 0x60], freq_mhz: Some(5180), signal_dbm: Some(-60.0), seen_ms_ago: Some(100), capability: 0x01, ies: ies.to_vec(), ..Bss::default() },
            beacon: ies::parse(&ies),
            heard_by: vec!["aa:bb:cc:00:11:22".into()],
            associated: false,
        };
        let nf = network_fields(&n, 1);
        let ns = network_sighting(&n, &nf);
        let y = ns.extra.clone().and_then(|e| e.wifi_network).expect("wifiNetwork");
        assert_eq!(nf[0].0, format!("{}/bssid", network_prefix(&y.key)));
        assert_eq!(y.key, key_of("10:20:30:40:50:60"));
        for (got, k) in [
            (&y.ssid, "ssid"), (&y.bssid, "bssid"), (&y.channel, "channel"), (&y.band, "band"), (&y.security, "security"),
            (&y.standards, "standards"), (&y.oui, "oui"), (&y.heard_by, "heard_by"),
        ] {
            assert_eq!(got, &v(&nf, k), "wifiNetwork.{k}");
        }
        assert_eq!(y.heard_by.as_deref(), Some("aa:bb:cc:00:11:22"));
        // A later pass hears it louder and fresher: same record.
        n.bss.signal_dbm = Some(-48.0);
        n.bss.seen_ms_ago = Some(4000);
        let later = network_sighting(&n, &network_fields(&n, 1));
        assert_eq!((serde_json::to_value(&later.extra).unwrap(), later.notes.clone()), (serde_json::to_value(&ns.extra).unwrap(), ns.notes.clone()));
    }

    #[test]
    fn quality_is_clamped() {
        assert_eq!(quality_pct(-30.0), 100);
        assert_eq!(quality_pct(-120.0), 0);
    }
}
