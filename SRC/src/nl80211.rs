// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! nl80211 — the kernel's own account of every Wi-Fi radio, link and BSS.
//!
//! Owns: the nl80211 numbers this agent reads (from `linux/nl80211.h`, which
//! is ABI and never renumbers), the five requests, and the pure parsers that
//! turn their replies into [`Phy`], [`Iface`], [`Station`] and [`Bss`].
//! Must not: publish, or know what a topic is.
//!
//! WHAT NEEDS A CAPABILITY. Every GET is unprivileged. `TRIGGER_SCAN` needs
//! `CAP_NET_ADMIN` and answers `EPERM` without it; the agent then reads the
//! kernel's cached scan results (whatever the last scan by anyone — usually
//! NetworkManager or wpa_supplicant — left) and says so in its detail.

use crate::netlink::{Attr, AttrWriter, GenlMessage, GenlSocket, NlError, NLM_F_DUMP};
use std::collections::BTreeMap;

pub const FAMILY: &str = "nl80211";

pub const CMD_GET_WIPHY: u8 = 1;
pub const CMD_GET_INTERFACE: u8 = 5;
pub const CMD_GET_STATION: u8 = 17;
pub const CMD_GET_SCAN: u8 = 32;
pub const CMD_TRIGGER_SCAN: u8 = 33;

pub const ATTR_WIPHY: u16 = 1;
pub const ATTR_WIPHY_NAME: u16 = 2;
pub const ATTR_IFINDEX: u16 = 3;
pub const ATTR_IFNAME: u16 = 4;
pub const ATTR_IFTYPE: u16 = 5;
pub const ATTR_MAC: u16 = 6;
pub const ATTR_STA_INFO: u16 = 21;
pub const ATTR_WIPHY_BANDS: u16 = 22;
pub const ATTR_SUPPORTED_IFTYPES: u16 = 32;
pub const ATTR_WIPHY_FREQ: u16 = 38;
pub const ATTR_SCAN_SSIDS: u16 = 45;
pub const ATTR_BSS: u16 = 47;
pub const ATTR_SSID: u16 = 52;
pub const ATTR_WIPHY_TX_POWER_LEVEL: u16 = 98;
pub const ATTR_CHANNEL_WIDTH: u16 = 159;
pub const ATTR_CENTER_FREQ1: u16 = 160;
pub const ATTR_SPLIT_WIPHY_DUMP: u16 = 174;

pub const BSS_BSSID: u16 = 1;
pub const BSS_FREQUENCY: u16 = 2;
pub const BSS_TSF: u16 = 3;
pub const BSS_BEACON_INTERVAL: u16 = 4;
pub const BSS_CAPABILITY: u16 = 5;
pub const BSS_INFORMATION_ELEMENTS: u16 = 6;
pub const BSS_SIGNAL_MBM: u16 = 7;
pub const BSS_SIGNAL_UNSPEC: u16 = 8;
pub const BSS_STATUS: u16 = 9;
pub const BSS_SEEN_MS_AGO: u16 = 10;
pub const BSS_BEACON_IES: u16 = 11;
pub const BSS_CHAN_WIDTH: u16 = 12;

pub const STA_INACTIVE_TIME: u16 = 1;
pub const STA_RX_BYTES: u16 = 2;
pub const STA_TX_BYTES: u16 = 3;
pub const STA_SIGNAL: u16 = 7;
pub const STA_TX_BITRATE: u16 = 8;
pub const STA_RX_PACKETS: u16 = 9;
pub const STA_TX_PACKETS: u16 = 10;
pub const STA_TX_RETRIES: u16 = 11;
pub const STA_TX_FAILED: u16 = 12;
pub const STA_SIGNAL_AVG: u16 = 13;
pub const STA_RX_BITRATE: u16 = 14;
pub const STA_CONNECTED_TIME: u16 = 16;
pub const STA_RX_BYTES64: u16 = 23;
pub const STA_TX_BYTES64: u16 = 24;
pub const STA_BEACON_SIGNAL_AVG: u16 = 27;

pub const RATE_BITRATE: u16 = 1;
pub const RATE_MCS: u16 = 2;
pub const RATE_BITRATE32: u16 = 5;

/// `enum nl80211_iftype`, as words.
pub fn iftype_name(t: u32) -> &'static str {
    match t {
        1 => "adhoc",
        2 => "station",
        3 => "ap",
        4 => "ap-vlan",
        5 => "wds",
        6 => "monitor",
        7 => "mesh",
        8 => "p2p-client",
        9 => "p2p-go",
        10 => "p2p-device",
        11 => "ocb",
        12 => "nan",
        _ => "unspecified",
    }
}

/// `enum nl80211_chan_width`, as MHz words.
pub fn width_name(w: u32) -> &'static str {
    match w {
        0 => "20 MHz (no HT)",
        1 => "20 MHz",
        2 => "40 MHz",
        3 => "80 MHz",
        4 => "80+80 MHz",
        5 => "160 MHz",
        6 => "5 MHz",
        7 => "10 MHz",
        8 => "1 MHz",
        9 => "2 MHz",
        10 => "4 MHz",
        11 => "8 MHz",
        12 => "16 MHz",
        13 => "320 MHz",
        _ => "unknown",
    }
}

/// `enum nl80211_band` index → the band a person names.
pub fn band_index_name(i: u16) -> &'static str {
    match i {
        0 => "2.4 GHz",
        1 => "5 GHz",
        2 => "60 GHz",
        3 => "6 GHz",
        4 => "900 MHz (S1G)",
        5 => "LC",
        _ => "other",
    }
}

/// The band a centre frequency sits in.
pub fn band_of(freq_mhz: u32) -> &'static str {
    match freq_mhz {
        2400..=2500 => "2.4 GHz",
        4900..=5925 => "5 GHz",
        5926..=7125 => "6 GHz",
        57000..=71000 => "60 GHz",
        _ => "other",
    }
}

/// IEEE channel number of a centre frequency (the `ieee80211_freq_to_channel`
/// arithmetic). `None` off every band.
pub fn channel_of(freq_mhz: u32) -> Option<u32> {
    match freq_mhz {
        2484 => Some(14),
        2407..=2483 => Some((freq_mhz - 2407) / 5),
        5935 => Some(2),
        5950..=7115 => Some((freq_mhz - 5950) / 5),
        4910..=4980 => Some((freq_mhz - 4000) / 5),
        5000..=5925 => Some((freq_mhz - 5000) / 5),
        58320..=70200 => Some((freq_mhz - 56160) / 2160),
        _ => None,
    }
}

/// One radio, as `GET_WIPHY` (split dump) describes it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Phy {
    pub index: u32,
    pub name: String,
    pub bands: Vec<&'static str>,
    pub modes: Vec<&'static str>,
}

/// One interface, as `GET_INTERFACE` describes it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Iface {
    pub ifindex: u32,
    pub name: String,
    pub wiphy: u32,
    pub mac: Option<[u8; 6]>,
    pub iftype: &'static str,
    pub ssid: Option<String>,
    pub freq_mhz: Option<u32>,
    pub center_freq1: Option<u32>,
    pub width: Option<&'static str>,
    pub tx_power_dbm: Option<f64>,
}

/// The link to one peer (in station mode: the AP), from `GET_STATION`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Station {
    pub mac: Option<[u8; 6]>,
    pub signal_dbm: Option<i8>,
    pub signal_avg_dbm: Option<i8>,
    pub beacon_signal_avg_dbm: Option<i8>,
    pub tx_bitrate_mbps: Option<f64>,
    pub rx_bitrate_mbps: Option<f64>,
    pub tx_mcs: Option<u8>,
    pub rx_bytes: Option<u64>,
    pub tx_bytes: Option<u64>,
    pub rx_packets: Option<u32>,
    pub tx_packets: Option<u32>,
    pub tx_retries: Option<u32>,
    pub tx_failed: Option<u32>,
    pub inactive_ms: Option<u32>,
    pub connected_s: Option<u32>,
}

/// One BSS a radio has heard, from `GET_SCAN`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Bss {
    pub bssid: [u8; 6],
    pub freq_mhz: Option<u32>,
    pub tsf: Option<u64>,
    pub beacon_interval: Option<u16>,
    pub capability: u16,
    /// dBm (`SIGNAL_MBM` / 100); radios that report only `SIGNAL_UNSPEC` leave it `None`.
    pub signal_dbm: Option<f64>,
    pub signal_unspec: Option<u8>,
    /// 0 authenticated, 1 associated, 2 IBSS joined — present only for OUR BSS.
    pub status: Option<u32>,
    pub seen_ms_ago: Option<u32>,
    pub ies: Vec<u8>,
}

fn mac6(a: &Attr) -> Option<[u8; 6]> {
    a.data.get(..6).and_then(|b| b.try_into().ok())
}

/// `aa:bb:cc:dd:ee:ff`.
pub fn mac_text(m: &[u8; 6]) -> String {
    m.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(":")
}

/// Merge the split `GET_WIPHY` dump: one radio arrives in many messages.
pub fn parse_phys(messages: &[GenlMessage]) -> Vec<Phy> {
    let mut by: BTreeMap<u32, Phy> = BTreeMap::new();
    for m in messages {
        let attrs = m.attrs();
        let Some(index) = attrs.find(ATTR_WIPHY).and_then(|a| a.u32()) else { continue };
        let phy = by.entry(index).or_insert_with(|| Phy { index, ..Phy::default() });
        if let Some(n) = attrs.find(ATTR_WIPHY_NAME) {
            phy.name = n.string();
        }
        if let Some(bands) = attrs.find(ATTR_WIPHY_BANDS) {
            for band in bands.nested() {
                let name = band_index_name(band.kind);
                if !phy.bands.contains(&name) {
                    phy.bands.push(name);
                }
            }
        }
        if let Some(types) = attrs.find(ATTR_SUPPORTED_IFTYPES) {
            for t in types.nested() {
                let name = iftype_name(t.kind as u32);
                if !phy.modes.contains(&name) {
                    phy.modes.push(name);
                }
            }
        }
    }
    by.into_values().collect()
}

pub fn parse_iface(m: &GenlMessage) -> Option<Iface> {
    let a = m.attrs();
    Some(Iface {
        ifindex: a.find(ATTR_IFINDEX)?.u32()?,
        name: a.find(ATTR_IFNAME).map(|x| x.string()).unwrap_or_default(),
        wiphy: a.find(ATTR_WIPHY).and_then(|x| x.u32()).unwrap_or(u32::MAX),
        mac: a.find(ATTR_MAC).as_ref().and_then(mac6),
        iftype: iftype_name(a.find(ATTR_IFTYPE).and_then(|x| x.u32()).unwrap_or(0)),
        ssid: a.find(ATTR_SSID).map(|x| String::from_utf8_lossy(x.data).into_owned()),
        freq_mhz: a.find(ATTR_WIPHY_FREQ).and_then(|x| x.u32()),
        center_freq1: a.find(ATTR_CENTER_FREQ1).and_then(|x| x.u32()),
        width: a.find(ATTR_CHANNEL_WIDTH).and_then(|x| x.u32()).map(width_name),
        tx_power_dbm: a.find(ATTR_WIPHY_TX_POWER_LEVEL).and_then(|x| x.u32()).map(|mbm| mbm as i32 as f64 / 100.0),
    })
}

fn rate_mbps(a: &Attr) -> (Option<f64>, Option<u8>) {
    let n = a.nested();
    let rate = n
        .find(RATE_BITRATE32)
        .and_then(|x| x.u32())
        .or_else(|| n.find(RATE_BITRATE).and_then(|x| x.u16()).map(u32::from))
        .map(|r| r as f64 / 10.0);
    (rate, n.find(RATE_MCS).and_then(|x| x.u8()))
}

pub fn parse_station(m: &GenlMessage) -> Option<Station> {
    let a = m.attrs();
    let info = a.find(ATTR_STA_INFO)?.nested();
    let s8 = |k| info.find(k).and_then(|x| x.u8()).map(|v| v as i8);
    let u32_ = |k| info.find(k).and_then(|x| x.u32());
    let (tx_bitrate_mbps, tx_mcs) = info.find(STA_TX_BITRATE).map(|x| rate_mbps(&x)).unwrap_or((None, None));
    let rx_bitrate_mbps = info.find(STA_RX_BITRATE).and_then(|x| rate_mbps(&x).0);
    Some(Station {
        mac: a.find(ATTR_MAC).as_ref().and_then(mac6),
        signal_dbm: s8(STA_SIGNAL),
        signal_avg_dbm: s8(STA_SIGNAL_AVG),
        beacon_signal_avg_dbm: s8(STA_BEACON_SIGNAL_AVG),
        tx_bitrate_mbps,
        rx_bitrate_mbps,
        tx_mcs,
        rx_bytes: info.find(STA_RX_BYTES64).and_then(|x| x.u64()).or_else(|| u32_(STA_RX_BYTES).map(u64::from)),
        tx_bytes: info.find(STA_TX_BYTES64).and_then(|x| x.u64()).or_else(|| u32_(STA_TX_BYTES).map(u64::from)),
        rx_packets: u32_(STA_RX_PACKETS),
        tx_packets: u32_(STA_TX_PACKETS),
        tx_retries: u32_(STA_TX_RETRIES),
        tx_failed: u32_(STA_TX_FAILED),
        inactive_ms: u32_(STA_INACTIVE_TIME),
        connected_s: u32_(STA_CONNECTED_TIME),
    })
}

pub fn parse_bss(m: &GenlMessage) -> Option<Bss> {
    let b = m.attrs().find(ATTR_BSS)?.nested();
    let bssid = b.find(BSS_BSSID).as_ref().and_then(mac6)?;
    // The probe-response IEs when there are any, else the beacon's.
    let ies = b
        .find(BSS_INFORMATION_ELEMENTS)
        .filter(|x| !x.data.is_empty())
        .or_else(|| b.find(BSS_BEACON_IES))
        .map(|x| x.data.to_vec())
        .unwrap_or_default();
    Some(Bss {
        bssid,
        freq_mhz: b.find(BSS_FREQUENCY).and_then(|x| x.u32()),
        tsf: b.find(BSS_TSF).and_then(|x| x.u64()),
        beacon_interval: b.find(BSS_BEACON_INTERVAL).and_then(|x| x.u16()),
        capability: b.find(BSS_CAPABILITY).and_then(|x| x.u16()).unwrap_or(0),
        signal_dbm: b.find(BSS_SIGNAL_MBM).and_then(|x| x.i32()).map(|mbm| mbm as f64 / 100.0),
        signal_unspec: b.find(BSS_SIGNAL_UNSPEC).and_then(|x| x.u8()),
        status: b.find(BSS_STATUS).and_then(|x| x.u32()),
        seen_ms_ago: b.find(BSS_SEEN_MS_AGO).and_then(|x| x.u32()),
        ies,
    })
}

/// A live nl80211 handle: the socket and the family id it resolved.
pub struct Nl80211 {
    sock: GenlSocket,
    family: u16,
}

impl Nl80211 {
    pub fn open() -> Result<Self, NlError> {
        let mut sock = GenlSocket::open()?;
        let family = sock.family_id(FAMILY)?;
        Ok(Nl80211 { sock, family })
    }

    pub fn phys(&mut self) -> Result<Vec<Phy>, NlError> {
        let mut a = AttrWriter::new();
        a.put_flag(ATTR_SPLIT_WIPHY_DUMP);
        Ok(parse_phys(&self.sock.request(self.family, CMD_GET_WIPHY, NLM_F_DUMP, &a)?))
    }

    pub fn interfaces(&mut self) -> Result<Vec<Iface>, NlError> {
        let replies = self.sock.request(self.family, CMD_GET_INTERFACE, NLM_F_DUMP, &AttrWriter::new())?;
        Ok(replies.iter().filter_map(parse_iface).collect())
    }

    pub fn stations(&mut self, ifindex: u32) -> Result<Vec<Station>, NlError> {
        let mut a = AttrWriter::new();
        a.put_u32(ATTR_IFINDEX, ifindex);
        Ok(self.sock.request(self.family, CMD_GET_STATION, NLM_F_DUMP, &a)?.iter().filter_map(parse_station).collect())
    }

    pub fn scan_results(&mut self, ifindex: u32) -> Result<Vec<Bss>, NlError> {
        let mut a = AttrWriter::new();
        a.put_u32(ATTR_IFINDEX, ifindex);
        Ok(self.sock.request(self.family, CMD_GET_SCAN, NLM_F_DUMP, &a)?.iter().filter_map(parse_bss).collect())
    }

    /// Ask for a fresh, active (wildcard-SSID) scan. Returns at once; the
    /// results are in the next [`Self::scan_results`] after a few seconds.
    pub fn trigger_scan(&mut self, ifindex: u32) -> Result<(), NlError> {
        let mut ssids = AttrWriter::new();
        ssids.put(1, &[]);
        let mut a = AttrWriter::new();
        a.put_u32(ATTR_IFINDEX, ifindex).put_nested(ATTR_SCAN_SSIDS, &ssids);
        self.sock.request(self.family, CMD_TRIGGER_SCAN, 0, &a).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(cmd: u8, a: &AttrWriter) -> GenlMessage {
        GenlMessage { cmd, attrs: a.bytes.clone() }
    }

    #[test]
    fn channel_arithmetic_matches_the_kernel() {
        assert_eq!(channel_of(2412), Some(1));
        assert_eq!(channel_of(2437), Some(6));
        assert_eq!(channel_of(2484), Some(14));
        assert_eq!(channel_of(5180), Some(36));
        assert_eq!(channel_of(5825), Some(165));
        assert_eq!(channel_of(5955), Some(1));
        assert_eq!(channel_of(6115), Some(33));
        assert_eq!(channel_of(58320), Some(1));
        assert_eq!(band_of(2437), "2.4 GHz");
        assert_eq!(band_of(5180), "5 GHz");
        assert_eq!(band_of(5955), "6 GHz");
        assert_eq!(channel_of(100), None);
    }

    #[test]
    fn an_interface_reply_parses() {
        let mut a = AttrWriter::new();
        a.put_u32(ATTR_IFINDEX, 3)
            .put_str(ATTR_IFNAME, "wlp0s20f3")
            .put_u32(ATTR_WIPHY, 0)
            .put(ATTR_MAC, &[0xaa, 0xbb, 0xcc, 1, 2, 3])
            .put_u32(ATTR_IFTYPE, 2)
            .put(ATTR_SSID, b"Bench")
            .put_u32(ATTR_WIPHY_FREQ, 5180)
            .put_u32(ATTR_CHANNEL_WIDTH, 3)
            .put_u32(ATTR_WIPHY_TX_POWER_LEVEL, 2200);
        let i = parse_iface(&msg(7, &a)).unwrap();
        assert_eq!(i.name, "wlp0s20f3");
        assert_eq!(i.iftype, "station");
        assert_eq!(i.ssid.as_deref(), Some("Bench"));
        assert_eq!(i.freq_mhz, Some(5180));
        assert_eq!(i.width, Some("80 MHz"));
        assert_eq!(i.tx_power_dbm, Some(22.0));
        assert_eq!(mac_text(&i.mac.unwrap()), "aa:bb:cc:01:02:03");
    }

    #[test]
    fn a_station_reply_parses_signal_rates_and_counters() {
        let mut tx = AttrWriter::new();
        tx.put_u32(RATE_BITRATE32, 8667).put(RATE_MCS, &[9]);
        let mut rx = AttrWriter::new();
        rx.put(RATE_BITRATE, &540u16.to_ne_bytes());
        let mut info = AttrWriter::new();
        info.put(STA_SIGNAL, &[(-52i8) as u8])
            .put_nested(STA_TX_BITRATE, &tx)
            .put_nested(STA_RX_BITRATE, &rx)
            .put(STA_RX_BYTES64, &123456789u64.to_ne_bytes())
            .put_u32(STA_TX_BYTES, 42)
            .put_u32(STA_INACTIVE_TIME, 30)
            .put_u32(STA_CONNECTED_TIME, 3600);
        let mut a = AttrWriter::new();
        a.put(ATTR_MAC, &[1, 2, 3, 4, 5, 6]).put_nested(ATTR_STA_INFO, &info);
        let s = parse_station(&msg(19, &a)).unwrap();
        assert_eq!(s.signal_dbm, Some(-52));
        assert_eq!(s.tx_bitrate_mbps, Some(866.7));
        assert_eq!(s.tx_mcs, Some(9));
        assert_eq!(s.rx_bitrate_mbps, Some(54.0));
        assert_eq!(s.rx_bytes, Some(123456789));
        assert_eq!(s.tx_bytes, Some(42));
        assert_eq!(s.connected_s, Some(3600));
    }

    #[test]
    fn a_bss_reply_parses_and_prefers_probe_ies() {
        let mut bss = AttrWriter::new();
        bss.put(BSS_BSSID, &[0x10, 0x20, 0x30, 0x40, 0x50, 0x60])
            .put_u32(BSS_FREQUENCY, 2437)
            .put(BSS_CAPABILITY, &0x0011u16.to_ne_bytes())
            .put_u32(BSS_SIGNAL_MBM, (-6700i32) as u32)
            .put_u32(BSS_SEEN_MS_AGO, 1200)
            .put_u32(BSS_STATUS, 1)
            .put(BSS_INFORMATION_ELEMENTS, &[0, 3, b'L', b'a', b'b'])
            .put(BSS_BEACON_IES, &[0, 3, b'X', b'X', b'X']);
        let mut a = AttrWriter::new();
        a.put_u32(ATTR_IFINDEX, 3).put_nested(ATTR_BSS, &bss);
        let b = parse_bss(&msg(34, &a)).unwrap();
        assert_eq!(mac_text(&b.bssid), "10:20:30:40:50:60");
        assert_eq!(b.freq_mhz, Some(2437));
        assert_eq!(b.signal_dbm, Some(-67.0));
        assert_eq!(b.capability, 0x11);
        assert_eq!(b.status, Some(1));
        assert_eq!(b.seen_ms_ago, Some(1200));
        assert_eq!(crate::ies::parse(&b.ies).ssid.as_deref(), Some("Lab"));
    }

    #[test]
    fn a_split_wiphy_dump_merges_into_one_radio() {
        let mut first = AttrWriter::new();
        first.put_u32(ATTR_WIPHY, 0).put_str(ATTR_WIPHY_NAME, "phy0");
        let mut bands = AttrWriter::new();
        bands.put_nested(0, &AttrWriter::new()).put_nested(1, &AttrWriter::new());
        let mut second = AttrWriter::new();
        second.put_u32(ATTR_WIPHY, 0).put_nested(ATTR_WIPHY_BANDS, &bands);
        let mut types = AttrWriter::new();
        types.put_flag(2).put_flag(3).put_flag(6);
        let mut third = AttrWriter::new();
        third.put_u32(ATTR_WIPHY, 0).put_nested(ATTR_SUPPORTED_IFTYPES, &types);
        let phys = parse_phys(&[msg(3, &first), msg(3, &second), msg(3, &third)]);
        assert_eq!(phys.len(), 1);
        assert_eq!(phys[0].name, "phy0");
        assert_eq!(phys[0].bands, vec!["2.4 GHz", "5 GHz"]);
        assert_eq!(phys[0].modes, vec!["station", "ap", "monitor"]);
    }

    #[test]
    fn a_reply_missing_its_key_is_skipped_not_invented() {
        assert!(parse_iface(&msg(7, &AttrWriter::new())).is_none());
        assert!(parse_bss(&msg(34, &AttrWriter::new())).is_none());
        assert!(parse_station(&msg(19, &AttrWriter::new())).is_none());
    }
}
