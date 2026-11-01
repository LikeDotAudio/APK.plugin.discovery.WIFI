// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! One survey pass: sysfs and nl80211 joined into what the bus is told.
//!
//! Owns: the join (radio ↔ phy ↔ interface ↔ link ↔ heard BSSs), the merge of
//! one BSSID heard by several radios into one network (strongest signal
//! wins, every hearer listed), the age cut, and the scan's own health — was a
//! fresh scan asked, and if not, why. Must not: publish.
//!
//! IDENTITY IS A MAC. A radio is its permanent MAC (`phyN/macaddress`), a
//! network is its BSSID. Never an IP, never an interface name (`wlan0` is
//! renamed by udev and reused across boots), never the SSID (one SSID is a
//! hundred BSSIDs on a campus).

use crate::ies::{self, Beacon};
use crate::nl80211::{self, Bss, Iface, Nl80211, Phy, Station};
use crate::sysfs::{self, Radio};
use std::collections::BTreeMap;
use std::path::Path;

/// How fresh the network list is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanMode {
    /// A scan was triggered by this agent (CAP_NET_ADMIN held).
    Active,
    /// Only the kernel's cached results: someone else's last scan.
    Cached(String),
    /// No nl80211 at all.
    Unavailable(String),
}

impl ScanMode {
    pub fn word(&self) -> String {
        match self {
            ScanMode::Active => "active".into(),
            ScanMode::Cached(why) => format!("cached ({why})"),
            ScanMode::Unavailable(why) => format!("unavailable ({why})"),
        }
    }
}

/// One radio, everything known about it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RadioView {
    pub sys: Radio,
    pub phy: Option<Phy>,
    /// The interface that carries the link — a station one first.
    pub iface: Option<Iface>,
    /// Every interface nl80211 lists on this radio (station, AP, monitor…).
    pub ifaces: Vec<Iface>,
    pub link: Option<Station>,
    pub associated_bssid: Option<String>,
    pub heard: usize,
}

impl RadioView {
    /// The radio's identity: its permanent MAC, else its first interface's.
    pub fn mac(&self) -> String {
        if !self.sys.mac.is_empty() {
            return self.sys.mac.clone();
        }
        self.iface.as_ref().and_then(|i| i.mac).map(|m| nl80211::mac_text(&m)).unwrap_or_default()
    }
    pub fn name(&self) -> String {
        self.iface.as_ref().map(|i| i.name.clone()).or_else(|| self.sys.interfaces.first().map(|i| i.name.clone())).unwrap_or_default()
    }
}

/// One BSSID, as heard by every radio that heard it.
#[derive(Debug, Clone, PartialEq)]
pub struct NetworkView {
    pub bssid: String,
    pub bss: Bss,
    pub beacon: Beacon,
    /// Radio MACs that heard it.
    pub heard_by: Vec<String>,
    pub associated: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Snapshot {
    pub radios: Vec<RadioView>,
    pub networks: Vec<NetworkView>,
    pub scan: Option<ScanMode>,
    /// Anything that went wrong this pass, in words, for the agent's detail.
    pub problems: Vec<String>,
}

/// The pure join — sysfs radios, nl80211 phys and interfaces, links and
/// scan results per interface index — so the tests can feed it whole.
pub fn join(
    sys: Vec<Radio>,
    phys: Vec<Phy>,
    ifaces: Vec<Iface>,
    links: &BTreeMap<u32, Vec<Station>>,
    scans: &BTreeMap<u32, Vec<Bss>>,
    max_age_ms: u32,
) -> (Vec<RadioView>, Vec<NetworkView>) {
    // Every phy nl80211 names, and every one sysfs names, once.
    let mut radios: Vec<RadioView> = sys.into_iter().map(|r| RadioView { sys: r, ..RadioView::default() }).collect();
    for phy in phys {
        match radios.iter_mut().find(|r| r.sys.phy == phy.name || r.sys.index == Some(phy.index)) {
            Some(r) => r.phy = Some(phy),
            None => radios.push(RadioView {
                sys: Radio { phy: phy.name.clone(), index: Some(phy.index), ..Radio::default() },
                phy: Some(phy),
                ..RadioView::default()
            }),
        }
    }
    for r in &mut radios {
        let index = r.phy.as_ref().map(|p| p.index).or(r.sys.index);
        r.ifaces = ifaces.iter().filter(|i| Some(i.wiphy) == index).cloned().collect();
        r.iface = r.ifaces.iter().find(|i| i.iftype == "station").or(r.ifaces.first()).cloned();
    }

    let mut networks: BTreeMap<String, NetworkView> = BTreeMap::new();
    for r in &mut radios {
        let radio_mac = r.mac();
        let Some(iface) = r.iface.clone() else { continue };
        let heard: Vec<&Bss> =
            scans.get(&iface.ifindex).map(|v| v.iter().filter(|b| b.seen_ms_ago.is_none_or(|ms| ms <= max_age_ms)).collect()).unwrap_or_default();
        r.heard = heard.len();
        for bss in heard {
            let bssid = nl80211::mac_text(&bss.bssid);
            let associated = bss.status == Some(1);
            if associated {
                r.associated_bssid = Some(bssid.clone());
            }
            let n = networks.entry(bssid.clone()).or_insert_with(|| NetworkView {
                bssid: bssid.clone(),
                bss: bss.clone(),
                beacon: ies::parse(&bss.ies),
                heard_by: Vec::new(),
                associated: false,
            });
            if bss.signal_dbm > n.bss.signal_dbm {
                n.bss = bss.clone();
                n.beacon = ies::parse(&bss.ies);
            }
            n.associated |= associated;
            if !radio_mac.is_empty() && !n.heard_by.contains(&radio_mac) {
                n.heard_by.push(radio_mac.clone());
            }
        }
        // The link: in station mode, the one station entry is the AP.
        let stations = links.get(&iface.ifindex).cloned().unwrap_or_default();
        r.link = match &r.associated_bssid {
            Some(b) => stations.iter().find(|s| s.mac.map(|m| nl80211::mac_text(&m)).as_deref() == Some(b.as_str())).cloned(),
            None => None,
        }
        .or_else(|| (iface.iftype == "station").then(|| stations.first().cloned()).flatten());
        if r.associated_bssid.is_none() {
            r.associated_bssid = r.link.as_ref().and_then(|s| s.mac).map(|m| nl80211::mac_text(&m));
        }
    }
    (radios, networks.into_values().collect())
}

/// One live pass. `trigger` asks for a fresh scan on every up station
/// interface; the results arrive in a later pass.
pub fn survey(sys_root: &Path, nl: &mut Option<Nl80211>, trigger: bool, max_age_ms: u32) -> Snapshot {
    let sys = sysfs::radios(sys_root);
    let mut problems = Vec::new();
    if nl.is_none() {
        match Nl80211::open() {
            Ok(h) => *nl = Some(h),
            Err(e) => {
                let (radios, _) = join(sys, Vec::new(), Vec::new(), &BTreeMap::new(), &BTreeMap::new(), max_age_ms);
                return Snapshot { radios, networks: Vec::new(), scan: Some(ScanMode::Unavailable(e.to_string())), problems: vec![e.to_string()] };
            }
        }
    }
    let Some(h) = nl.as_mut() else { return Snapshot::default() };
    let phys = h.phys().unwrap_or_else(|e| {
        problems.push(format!("wiphy dump: {e}"));
        Vec::new()
    });
    let ifaces = match h.interfaces() {
        Ok(v) => v,
        Err(e) => {
            // A socket that errs on the interface dump is not trusted again.
            problems.push(format!("interface dump: {e}"));
            *nl = None;
            let (radios, _) = join(sys, phys, Vec::new(), &BTreeMap::new(), &BTreeMap::new(), max_age_ms);
            return Snapshot { radios, networks: Vec::new(), scan: Some(ScanMode::Unavailable(problems[0].clone())), problems };
        }
    };
    let mut scan = None;
    let mut links = BTreeMap::new();
    let mut scans = BTreeMap::new();
    for i in &ifaces {
        if i.iftype != "station" {
            continue;
        }
        if trigger {
            let mode = match h.trigger_scan(i.ifindex) {
                Ok(()) => ScanMode::Active,
                Err(e) if e.errno == libc::EBUSY => ScanMode::Active,
                Err(e) if e.errno == libc::EPERM => ScanMode::Cached("no CAP_NET_ADMIN to trigger a scan".into()),
                Err(e) if e.errno == libc::ENETDOWN => ScanMode::Cached(format!("{} is down", i.name)),
                Err(e) => ScanMode::Cached(e.to_string()),
            };
            // Active anywhere is active.
            if scan.as_ref() != Some(&ScanMode::Active) {
                scan = Some(mode);
            }
        }
        match h.stations(i.ifindex) {
            Ok(s) => {
                links.insert(i.ifindex, s);
            }
            Err(e) if e.errno == libc::ENOENT || e.errno == libc::ENOLINK => {}
            Err(e) => problems.push(format!("{} station: {e}", i.name)),
        }
        match h.scan_results(i.ifindex) {
            Ok(s) => {
                // TRAFFIC, counted for the loopback telemetry (ROAD-3478): one
                // scan-results dump the kernel answered for this station.
                apk_plugin_runner::loopback::packet_received();
                scans.insert(i.ifindex, s);
            }
            Err(e) => problems.push(format!("{} scan results: {e}", i.name)),
        }
    }
    let (radios, networks) = join(sys, phys, ifaces, &links, &scans, max_age_ms);
    Snapshot { radios, networks, scan, problems }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bss(mac: u8, signal: f64, status: Option<u32>, seen: u32) -> Bss {
        Bss {
            bssid: [0x10, 0, 0, 0, 0, mac],
            freq_mhz: Some(2437),
            signal_dbm: Some(signal),
            status,
            seen_ms_ago: Some(seen),
            ies: vec![0, 3, b'L', b'a', b'b'],
            ..Bss::default()
        }
    }

    fn iface(ifindex: u32, wiphy: u32, name: &str) -> Iface {
        Iface { ifindex, wiphy, name: name.into(), iftype: "station", mac: Some([2, 0, 0, 0, 0, ifindex as u8]), ..Iface::default() }
    }

    #[test]
    fn two_radios_hearing_one_bssid_make_one_network_with_both_hearers() {
        let sys = vec![
            Radio { phy: "phy0".into(), index: Some(0), mac: "aa:00:00:00:00:00".into(), ..Radio::default() },
            Radio { phy: "phy1".into(), index: Some(1), mac: "bb:00:00:00:00:00".into(), ..Radio::default() },
        ];
        let phys = vec![Phy { index: 0, name: "phy0".into(), ..Phy::default() }, Phy { index: 1, name: "phy1".into(), ..Phy::default() }];
        let ifaces = vec![iface(3, 0, "wlan0"), iface(4, 1, "wlan1")];
        let mut scans = BTreeMap::new();
        scans.insert(3, vec![bss(1, -70.0, Some(1), 100), bss(2, -80.0, None, 999_999)]);
        scans.insert(4, vec![bss(1, -50.0, None, 100)]);
        let mut links = BTreeMap::new();
        links.insert(3, vec![Station { mac: Some([0x10, 0, 0, 0, 0, 1]), signal_dbm: Some(-70), ..Station::default() }]);
        let (radios, nets) = join(sys, phys, ifaces, &links, &scans, 60_000);
        assert_eq!(nets.len(), 1, "the stale BSS is cut by age");
        let n = &nets[0];
        assert_eq!(n.bssid, "10:00:00:00:00:01");
        assert_eq!(n.bss.signal_dbm, Some(-50.0), "the strongest hearing wins");
        assert!(n.associated);
        assert_eq!(n.heard_by, vec!["aa:00:00:00:00:00", "bb:00:00:00:00:00"]);
        assert_eq!(radios[0].associated_bssid.as_deref(), Some("10:00:00:00:00:01"));
        assert_eq!(radios[0].link.as_ref().unwrap().signal_dbm, Some(-70));
        assert_eq!(radios[1].associated_bssid, None);
        assert_eq!(radios[0].heard, 1);
    }

    #[test]
    fn a_radio_only_nl80211_knows_is_still_a_radio() {
        let (radios, _) = join(Vec::new(), vec![Phy { index: 2, name: "phy2".into(), ..Phy::default() }], vec![iface(9, 2, "wlx")], &BTreeMap::new(), &BTreeMap::new(), 1);
        assert_eq!(radios.len(), 1);
        assert_eq!(radios[0].name(), "wlx");
        assert_eq!(radios[0].mac(), "02:00:00:00:00:09");
    }

    #[test]
    fn a_blocked_radio_with_no_interface_is_still_listed() {
        let sys = vec![Radio { phy: "phy0".into(), mac: "aa:00:00:00:00:00".into(), ..Radio::default() }];
        let (radios, nets) = join(sys, Vec::new(), Vec::new(), &BTreeMap::new(), &BTreeMap::new(), 1);
        assert_eq!(radios.len(), 1);
        assert!(radios[0].iface.is_none());
        assert!(nets.is_empty());
    }
}
