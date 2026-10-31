// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! 802.11 information elements — what a beacon says about its network.
//!
//! Owns: the TLV walk over a BSS's IEs and the few elements worth reading —
//! SSID, channel, country, RSN and WPA (security), HT/VHT/HE/EHT (which
//! generation), WPS, 802.11r/k/v. Pure: bytes in, a [`Beacon`] out.
//!
//! THE SECURITY WORD is derived from the AKM suites the AP offers, never from
//! the SSID or a vendor string: SAE is WPA3, PSK is WPA2, 802.1X is
//! Enterprise, OWE is Enhanced Open, no RSN/WPA with the privacy bit is WEP,
//! and nothing at all is Open. A transition-mode AP offering PSK and SAE says
//! both (`WPA2/WPA3-Personal`).

/// What one beacon (or probe response) carried.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Beacon {
    /// `None` when the element is absent; `Some("")` for a hidden network.
    pub ssid: Option<String>,
    /// The raw SSID bytes were zero-length or all NUL.
    pub hidden: bool,
    /// From the DS parameter set, or the HT operation's primary channel.
    pub channel: Option<u8>,
    pub country: Option<String>,
    pub rsn: Option<Suites>,
    pub wpa: Option<Suites>,
    /// 802.11n / ac / ax / be, in that order, as present.
    pub standards: Vec<&'static str>,
    pub wps: bool,
    /// 802.11r (mobility domain), k (RM capabilities), v (BSS transition).
    pub roaming: Vec<&'static str>,
    /// Every element id seen, in order — the raw shape, for anyone curious.
    pub element_ids: Vec<u8>,
}

/// An RSN (or legacy WPA) element's suites.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Suites {
    pub group: Option<&'static str>,
    pub pairwise: Vec<&'static str>,
    pub akm: Vec<&'static str>,
    /// Management frame protection: `required`, `capable` or absent.
    pub pmf: Option<&'static str>,
}

const OUI_IEEE: [u8; 3] = [0x00, 0x0f, 0xac];
const OUI_MICROSOFT: [u8; 3] = [0x00, 0x50, 0xf2];

pub const EID_SSID: u8 = 0;
pub const EID_DS: u8 = 3;
pub const EID_COUNTRY: u8 = 7;
pub const EID_HT_CAP: u8 = 45;
pub const EID_RSN: u8 = 48;
pub const EID_MOBILITY_DOMAIN: u8 = 54;
pub const EID_HT_OPERATION: u8 = 61;
pub const EID_RM_CAPS: u8 = 70;
pub const EID_EXT_CAPS: u8 = 127;
pub const EID_VHT_CAP: u8 = 191;
pub const EID_VENDOR: u8 = 221;
pub const EID_EXTENSION: u8 = 255;
const EXT_HE_CAP: u8 = 35;
const EXT_EHT_CAP: u8 = 108;

/// The capability field's privacy bit (WEP or better is in use).
pub const CAP_PRIVACY: u16 = 1 << 4;
pub const CAP_ESS: u16 = 1 << 0;
pub const CAP_IBSS: u16 = 1 << 1;

fn cipher(t: u8) -> &'static str {
    match t {
        1 => "WEP-40",
        2 => "TKIP",
        4 => "CCMP",
        5 => "WEP-104",
        6 => "BIP-CMAC-128",
        8 => "GCMP-128",
        9 => "GCMP-256",
        10 => "CCMP-256",
        _ => "other",
    }
}

fn akm(t: u8) -> &'static str {
    match t {
        1 => "802.1X",
        2 => "PSK",
        3 => "FT-802.1X",
        4 => "FT-PSK",
        5 => "802.1X-SHA256",
        6 => "PSK-SHA256",
        8 => "SAE",
        9 => "FT-SAE",
        11 => "802.1X-SuiteB",
        12 => "802.1X-SuiteB-192",
        13 => "FT-802.1X-SHA384",
        18 => "OWE",
        24 => "SAE-EXT-KEY",
        25 => "FT-SAE-EXT-KEY",
        _ => "other",
    }
}

/// Walk an IE blob into `(id, body)` pairs; a truncated tail ends the walk.
pub fn elements(bytes: &[u8]) -> Vec<(u8, &[u8])> {
    let mut out = Vec::new();
    let mut at = 0;
    while at + 2 <= bytes.len() {
        let (id, len) = (bytes[at], bytes[at + 1] as usize);
        let Some(body) = bytes.get(at + 2..at + 2 + len) else { break };
        out.push((id, body));
        at += 2 + len;
    }
    out
}

/// Parse an RSN body (or a WPA vendor body after its OUI+type). A truncated
/// element keeps whatever was whole: an AP that sends a group cipher only is
/// still "RSN with CCMP".
fn suites(body: &[u8], oui: [u8; 3]) -> Suites {
    let mut s = Suites::default();
    // version
    let mut at = 2;
    let suite = |b: &[u8]| -> Option<u8> { (b.len() >= 4 && b[..3] == oui).then_some(b[3]) };
    if let Some(g) = body.get(at..at + 4) {
        s.group = suite(g).map(cipher);
        at += 4;
    } else {
        return s;
    }
    let count = |at: usize| body.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize);
    let Some(n) = count(at) else { return s };
    at += 2;
    for _ in 0..n {
        let Some(p) = body.get(at..at + 4) else { return s };
        if let Some(t) = suite(p) {
            s.pairwise.push(cipher(t));
        }
        at += 4;
    }
    let Some(n) = count(at) else { return s };
    at += 2;
    for _ in 0..n {
        let Some(p) = body.get(at..at + 4) else { return s };
        if let Some(t) = suite(p) {
            s.akm.push(akm(t));
        }
        at += 4;
    }
    if let Some(caps) = count(at) {
        s.pmf = if caps & (1 << 6) != 0 {
            Some("required")
        } else if caps & (1 << 7) != 0 {
            Some("capable")
        } else {
            None
        };
    }
    s
}

/// Everything worth reading out of one IE blob.
pub fn parse(bytes: &[u8]) -> Beacon {
    let mut b = Beacon::default();
    for (id, body) in elements(bytes) {
        b.element_ids.push(id);
        match id {
            EID_SSID if b.ssid.is_none() => {
                b.hidden = body.is_empty() || body.iter().all(|&c| c == 0);
                b.ssid = Some(if b.hidden { String::new() } else { String::from_utf8_lossy(body).into_owned() });
            }
            EID_DS => b.channel = body.first().copied().or(b.channel),
            EID_HT_OPERATION if b.channel.is_none() => b.channel = body.first().copied(),
            EID_COUNTRY if body.len() >= 2 => {
                b.country = Some(String::from_utf8_lossy(&body[..2]).trim().to_string());
            }
            EID_RSN => b.rsn = Some(suites(body, OUI_IEEE)),
            EID_HT_CAP => push_once(&mut b.standards, "n"),
            EID_VHT_CAP => push_once(&mut b.standards, "ac"),
            EID_EXTENSION => match body.first() {
                Some(&EXT_HE_CAP) => push_once(&mut b.standards, "ax"),
                Some(&EXT_EHT_CAP) => push_once(&mut b.standards, "be"),
                _ => {}
            },
            EID_MOBILITY_DOMAIN => push_once(&mut b.roaming, "r"),
            EID_RM_CAPS => push_once(&mut b.roaming, "k"),
            // Extended capabilities bit 19: BSS transition management.
            EID_EXT_CAPS if body.get(2).is_some_and(|byte| byte & (1 << 3) != 0) => push_once(&mut b.roaming, "v"),
            EID_VENDOR if body.len() >= 4 && body[..3] == OUI_MICROSOFT => match body[3] {
                1 => b.wpa = Some(suites(&body[4..], OUI_MICROSOFT)),
                4 => b.wps = true,
                _ => {}
            },
            _ => {}
        }
    }
    let order = ["n", "ac", "ax", "be"];
    b.standards.sort_by_key(|s| order.iter().position(|o| o == s));
    b.roaming.sort();
    b
}

fn push_once(v: &mut Vec<&'static str>, s: &'static str) {
    if !v.contains(&s) {
        v.push(s);
    }
}

/// The one word a person reads: `Open`, `WEP`, `WPA`, `WPA2-Personal`,
/// `WPA3-Personal`, `WPA2/WPA3-Personal`, `WPA2-Enterprise`,
/// `WPA3-Enterprise`, `OWE`.
pub fn security(beacon: &Beacon, capability: u16) -> String {
    if let Some(rsn) = &beacon.rsn {
        let has = |names: &[&str]| rsn.akm.iter().any(|a| names.contains(a));
        let sae = has(&["SAE", "FT-SAE", "SAE-EXT-KEY", "FT-SAE-EXT-KEY"]);
        let psk = has(&["PSK", "FT-PSK", "PSK-SHA256"]);
        let suite_b = has(&["802.1X-SuiteB", "802.1X-SuiteB-192", "FT-802.1X-SHA384"]);
        let eap = has(&["802.1X", "FT-802.1X", "802.1X-SHA256"]);
        let owe = has(&["OWE"]);
        return match () {
            _ if sae && psk => "WPA2/WPA3-Personal",
            _ if sae => "WPA3-Personal",
            _ if suite_b => "WPA3-Enterprise",
            _ if eap && rsn.pmf == Some("required") => "WPA3-Enterprise",
            _ if eap => "WPA2-Enterprise",
            _ if owe => "OWE",
            _ if psk => "WPA2-Personal",
            _ => "RSN",
        }
        .to_string();
    }
    if beacon.wpa.is_some() {
        return "WPA".into();
    }
    if capability & CAP_PRIVACY != 0 {
        return "WEP".into();
    }
    "Open".into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A WPA2/WPA3 transition beacon, as an AP sends it: SSID "Bench",
    /// DS channel 6, country CA, RSN CCMP with PSK+SAE and MFP capable, HT,
    /// VHT, HE, WPS, mobility domain.
    fn transition_beacon() -> Vec<u8> {
        let mut v = vec![0, 5];
        v.extend(b"Bench");
        v.extend([3, 1, 6]);
        v.extend([7, 6, b'C', b'A', b' ', 1, 11, 20]);
        v.extend([
            48, 24, // RSN
            1, 0, // version
            0x00, 0x0f, 0xac, 4, // group CCMP
            1, 0, 0x00, 0x0f, 0xac, 4, // pairwise CCMP
            2, 0, 0x00, 0x0f, 0xac, 2, 0x00, 0x0f, 0xac, 8, // AKM PSK, SAE
            0x80, 0x00, // caps: MFPC
        ]);
        v.extend([45, 2, 0, 0]);
        v.extend([191, 1, 0]);
        v.extend([255, 2, 35, 0]);
        v.extend([221, 5, 0x00, 0x50, 0xf2, 4, 0]);
        v.extend([54, 3, 0, 0, 0]);
        v
    }

    #[test]
    fn a_transition_beacon_reads_whole() {
        let b = parse(&transition_beacon());
        assert_eq!(b.ssid.as_deref(), Some("Bench"));
        assert!(!b.hidden);
        assert_eq!(b.channel, Some(6));
        assert_eq!(b.country.as_deref(), Some("CA"));
        let rsn = b.rsn.clone().unwrap();
        assert_eq!(rsn.group, Some("CCMP"));
        assert_eq!(rsn.pairwise, vec!["CCMP"]);
        assert_eq!(rsn.akm, vec!["PSK", "SAE"]);
        assert_eq!(rsn.pmf, Some("capable"));
        assert_eq!(b.standards, vec!["n", "ac", "ax"]);
        assert!(b.wps);
        assert_eq!(b.roaming, vec!["r"]);
        assert_eq!(security(&b, CAP_ESS | CAP_PRIVACY), "WPA2/WPA3-Personal");
    }

    #[test]
    fn a_hidden_network_is_hidden_not_nameless_garbage() {
        let b = parse(&[0, 4, 0, 0, 0, 0]);
        assert!(b.hidden);
        assert_eq!(b.ssid.as_deref(), Some(""));
        assert!(parse(&[0, 0]).hidden);
    }

    #[test]
    fn security_without_rsn_falls_back_to_wpa_then_privacy_then_open() {
        let wpa = [221, 8, 0x00, 0x50, 0xf2, 1, 1, 0, 0x00, 0x50];
        let b = parse(&wpa);
        assert!(b.wpa.is_some());
        assert_eq!(security(&b, CAP_PRIVACY), "WPA");
        assert_eq!(security(&Beacon::default(), CAP_PRIVACY), "WEP");
        assert_eq!(security(&Beacon::default(), CAP_ESS), "Open");
    }

    #[test]
    fn enterprise_and_owe_are_named() {
        let rsn = |akm: u8, caps: u8| {
            let b = [48, 20, 1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, akm, caps, 0];
            parse(&b)
        };
        assert_eq!(security(&rsn(1, 0), 0), "WPA2-Enterprise");
        assert_eq!(security(&rsn(5, 0x40), 0), "WPA3-Enterprise");
        assert_eq!(security(&rsn(18, 0x40), 0), "OWE");
        assert_eq!(security(&rsn(8, 0x40), 0), "WPA3-Personal");
        assert_eq!(rsn(8, 0x40).rsn.unwrap().pmf, Some("required"));
    }

    #[test]
    fn a_truncated_element_keeps_what_was_whole() {
        // RSN that stops after the group cipher.
        let b = parse(&[48, 6, 1, 0, 0, 0x0f, 0xac, 4]);
        assert_eq!(b.rsn.as_ref().unwrap().group, Some("CCMP"));
        assert!(b.rsn.as_ref().unwrap().akm.is_empty());
        // An element whose length overruns the blob ends the walk.
        assert_eq!(elements(&[0, 9, b'a']).len(), 0);
    }

    #[test]
    fn eht_and_bss_transition_are_seen() {
        let b = parse(&[255, 1, 108, 127, 3, 0, 0, 0x08]);
        assert_eq!(b.standards, vec!["be"]);
        assert_eq!(b.roaming, vec!["v"]);
    }
}
