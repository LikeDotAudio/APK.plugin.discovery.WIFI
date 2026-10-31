// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Commands — the four things this agent can be asked to DO, and their words.
//!
//! Two doors, one grammar:
//!
//! ```text
//! APK.audio/System/Protocols/wifi/outgoing/command          JSON, not retained
//!     {"id": "...", "verb": "scan" | "connect" | "disconnect" | "radio",
//!      "radio": "<permanent MAC | topic key | interface | phyN>",   (optional with one radio)
//!      "ssid": "...", "psk": "...",                                  (connect)
//!      "on": true | false}                                           (radio; absent = toggle)
//! APK.audio/System/Protocols/wifi/Device/{radio}/Control/{Scan|Disconnect|Radio}
//!     the panel's buttons; Radio's payload is on/off/true/false/1/0, anything else toggles
//! ```
//!
//! Answered once, unretained, on `…/wifi/incoming/result`:
//! `{"id", "verb", "radio", "ok", "detail" | "error"}`. A PSK is never echoed,
//! never logged, never retained — a retained request is a replay and is
//! ignored before it is parsed.

use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verb {
    Scan,
    Connect { ssid: String, psk: Option<String> },
    Disconnect,
    /// `None` toggles.
    Radio(Option<bool>),
}

impl Verb {
    pub fn word(&self) -> &'static str {
        match self {
            Verb::Scan => "scan",
            Verb::Connect { .. } => "connect",
            Verb::Disconnect => "disconnect",
            Verb::Radio(_) => "radio",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub id: Option<String>,
    /// What the caller named the radio by; `None` means "the only one".
    pub radio: Option<String>,
    pub verb: Verb,
}

fn switch_word(s: &str) -> Option<bool> {
    match s.trim().to_ascii_lowercase().as_str() {
        "on" | "true" | "1" | "enable" | "enabled" => Some(true),
        "off" | "false" | "0" | "disable" | "disabled" => Some(false),
        _ => None,
    }
}

/// Parse `outgoing/command`. The error says what was wrong, never the PSK.
pub fn parse(payload: &[u8]) -> Result<Command, (Option<String>, String)> {
    let v: Value = serde_json::from_slice(payload).map_err(|e| (None, format!("not JSON: {e}")))?;
    let id = v.get("id").map(|i| i.as_str().map(str::to_string).unwrap_or_else(|| i.to_string()));
    let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    let verb = match s("verb").as_deref().map(str::to_ascii_lowercase).as_deref() {
        Some("scan") => Verb::Scan,
        Some("disconnect") => Verb::Disconnect,
        Some("connect") => {
            let ssid = s("ssid").filter(|x| !x.is_empty()).ok_or((id.clone(), "connect needs an ssid".to_string()))?;
            Verb::Connect { ssid, psk: s("psk").filter(|x| !x.is_empty()) }
        }
        Some("radio") => Verb::Radio(match v.get("on") {
            Some(Value::Bool(b)) => Some(*b),
            Some(Value::String(w)) => switch_word(w),
            _ => None,
        }),
        Some(other) => return Err((id, format!("unknown verb {other:?} (scan, connect, disconnect, radio)"))),
        None => return Err((id, "no verb".into())),
    };
    Ok(Command { id, radio: s("radio").filter(|x| !x.is_empty()), verb })
}

/// Parse a panel press: `…/Device/{key}/Control/{Verb}`.
pub fn parse_control(key: &str, verb: &str, payload: &[u8]) -> Result<Command, String> {
    let text = String::from_utf8_lossy(payload);
    let verb = match verb {
        "Scan" => Verb::Scan,
        "Disconnect" => Verb::Disconnect,
        "Radio" => Verb::Radio(switch_word(&text)),
        other => return Err(format!("no control {other:?} (Scan, Disconnect, Radio)")),
    };
    Ok(Command { id: None, radio: Some(key.to_string()), verb })
}

/// One radio as a command can name it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub key: String,
    pub mac: String,
    pub phy: String,
    pub iface: Option<String>,
}

/// Which radio a command means. With one radio, naming it is optional.
pub fn resolve<'a>(named: Option<&str>, radios: &'a [Target]) -> Result<&'a Target, String> {
    match named {
        None if radios.len() == 1 => Ok(&radios[0]),
        None if radios.is_empty() => Err("this host has no Wi-Fi radio".into()),
        None => Err(format!("{} radios here; name one by MAC, key, interface or phy", radios.len())),
        Some(n) => {
            let n = n.trim().to_ascii_lowercase();
            radios
                .iter()
                .find(|t| t.key.to_ascii_lowercase() == n || t.mac == n || t.phy == n || t.iface.as_deref() == Some(n.as_str()))
                .ok_or(format!("no radio {n:?} here"))
        }
    }
}

/// The answer document.
pub fn answer(cmd_id: Option<&str>, verb: &str, radio: Option<&str>, outcome: &Result<String, String>) -> Value {
    match outcome {
        Ok(detail) => json!({"id": cmd_id, "verb": verb, "radio": radio, "ok": true, "detail": detail}),
        Err(error) => json!({"id": cmd_id, "verb": verb, "radio": radio, "ok": false, "error": error}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_four_verbs_parse() {
        assert_eq!(parse(br#"{"verb":"scan"}"#).unwrap().verb, Verb::Scan);
        assert_eq!(parse(br#"{"verb":"Disconnect","radio":"wlan0"}"#).unwrap().radio.as_deref(), Some("wlan0"));
        assert_eq!(
            parse(br#"{"id":7,"verb":"connect","ssid":"Bench","psk":"hunter22"}"#).unwrap(),
            Command { id: Some("7".into()), radio: None, verb: Verb::Connect { ssid: "Bench".into(), psk: Some("hunter22".into()) } }
        );
        assert_eq!(parse(br#"{"verb":"radio","on":false}"#).unwrap().verb, Verb::Radio(Some(false)));
        assert_eq!(parse(br#"{"verb":"radio"}"#).unwrap().verb, Verb::Radio(None));
    }

    #[test]
    fn a_bad_command_is_named_and_never_echoes_the_psk() {
        let (id, why) = parse(br#"{"id":"a","verb":"connect","psk":"s3cret"}"#).unwrap_err();
        assert_eq!(id.as_deref(), Some("a"));
        assert!(why.contains("ssid") && !why.contains("s3cret"));
        assert!(parse(br#"{"verb":"fly"}"#).unwrap_err().1.contains("unknown verb"));
        assert!(parse(b"nope").is_err());
    }

    #[test]
    fn panel_presses_parse() {
        assert_eq!(parse_control("k", "Radio", b"OFF").unwrap().verb, Verb::Radio(Some(false)));
        assert_eq!(parse_control("k", "Radio", b"press").unwrap().verb, Verb::Radio(None));
        assert_eq!(parse_control("k", "Scan", b"").unwrap().radio.as_deref(), Some("k"));
        assert!(parse_control("k", "Explode", b"").is_err());
    }

    #[test]
    fn a_radio_is_found_by_any_of_its_names() {
        let t = vec![
            Target { key: "wifi_aa".into(), mac: "aa:00:00:00:00:00".into(), phy: "phy0".into(), iface: Some("wlan0".into()) },
            Target { key: "wifi_bb".into(), mac: "bb:00:00:00:00:00".into(), phy: "phy1".into(), iface: None },
        ];
        assert_eq!(resolve(Some("WLAN0"), &t).unwrap().phy, "phy0");
        assert_eq!(resolve(Some("bb:00:00:00:00:00"), &t).unwrap().phy, "phy1");
        assert_eq!(resolve(Some("wifi_bb"), &t).unwrap().phy, "phy1");
        assert!(resolve(None, &t).is_err());
        assert_eq!(resolve(None, &t[..1]).unwrap().phy, "phy0");
        assert!(resolve(None, &[]).is_err());
    }
}
