// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! NetworkManager over the host's system bus — the only way this agent
//! CHANGES anything: connect, disconnect, radio on/off, and a scan asked of
//! the manager that owns the radio.
//!
//! Owns: the D-Bus calls (zbus, blocking API) and the words of each refusal.
//! Must not: be reached for reading. Everything the agent reports comes from
//! nl80211 and sysfs, so a host without NetworkManager (wpa_supplicant alone,
//! iwd, a Pi image of an older year) still reports every radio and network;
//! only the commands are refused there, with the reason named.
//!
//! WHY NOT nl80211 CONNECT. Associating with nl80211 alone leaves the 4-way
//! handshake, DHCP and the routing table to no one — and fights the manager
//! that owns the radio, which would undo it seconds later. The manager is the
//! owner; the agent asks it.
//!
//! THE SOCKET. The compose file bind-mounts `/run/dbus/system_bus_socket`;
//! zbus finds it at its default address. The container runs as root, which
//! NetworkManager's polkit policy lets change the network.

use std::collections::HashMap;
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

const NM: &str = "org.freedesktop.NetworkManager";
const NM_PATH: &str = "/org/freedesktop/NetworkManager";
const NM_DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const NM_WIRELESS: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const NM_SETTINGS: &str = "org.freedesktop.NetworkManager.Settings";
const NM_SETTINGS_PATH: &str = "/org/freedesktop/NetworkManager/Settings";
const NM_CONNECTION: &str = "org.freedesktop.NetworkManager.Settings.Connection";

/// A live line to NetworkManager.
pub struct Manager {
    conn: Connection,
    pub version: String,
}

fn said(what: &str, e: impl std::fmt::Display) -> String {
    format!("{what}: {e}")
}

impl Manager {
    /// Reach the system bus and NetworkManager on it, or say which failed.
    pub fn connect() -> Result<Manager, String> {
        let conn = Connection::system().map_err(|e| said("no system bus (is /run/dbus/system_bus_socket mounted?)", e))?;
        let root = Proxy::new(&conn, NM, NM_PATH, NM).map_err(|e| said("NetworkManager proxy", e))?;
        let version: String = root.get_property("Version").map_err(|e| said("NetworkManager is not on the system bus", e))?;
        Ok(Manager { conn, version })
    }

    fn root(&self) -> Result<Proxy<'_>, String> {
        Proxy::new(&self.conn, NM, NM_PATH, NM).map_err(|e| said("NetworkManager proxy", e))
    }

    fn device(&self, iface: &str) -> Result<OwnedObjectPath, String> {
        self.root()?
            .call("GetDeviceByIpIface", &(iface,))
            .map_err(|e| said(&format!("NetworkManager does not manage {iface}"), e))
    }

    /// `WirelessEnabled` — the manager's own radio switch (all radios).
    pub fn wireless_enabled(&self) -> Result<bool, String> {
        self.root()?.get_property("WirelessEnabled").map_err(|e| said("WirelessEnabled", e))
    }

    pub fn set_wireless(&self, on: bool) -> Result<(), String> {
        self.root()?.set_property("WirelessEnabled", on).map_err(|e| said("set WirelessEnabled", e))
    }

    pub fn request_scan(&self, iface: &str) -> Result<(), String> {
        let dev = self.device(iface)?;
        let p = Proxy::new(&self.conn, NM, dev.as_str(), NM_WIRELESS).map_err(|e| said("wireless device proxy", e))?;
        let options: HashMap<&str, Value> = HashMap::new();
        p.call::<_, _, ()>("RequestScan", &(options,)).map_err(|e| said("RequestScan", e))
    }

    pub fn disconnect(&self, iface: &str) -> Result<(), String> {
        let dev = self.device(iface)?;
        let p = Proxy::new(&self.conn, NM, dev.as_str(), NM_DEVICE).map_err(|e| said("device proxy", e))?;
        p.call::<_, _, ()>("Disconnect", &()).map_err(|e| said("Disconnect", e))
    }

    /// A saved profile whose 802-11-wireless.ssid is `ssid`, if there is one.
    fn saved_profile(&self, ssid: &str) -> Result<Option<OwnedObjectPath>, String> {
        let settings = Proxy::new(&self.conn, NM, NM_SETTINGS_PATH, NM_SETTINGS).map_err(|e| said("settings proxy", e))?;
        let paths: Vec<OwnedObjectPath> = settings.call("ListConnections", &()).map_err(|e| said("ListConnections", e))?;
        for path in paths {
            let Ok(c) = Proxy::new(&self.conn, NM, path.to_string(), NM_CONNECTION) else { continue };
            let Ok(s): Result<HashMap<String, HashMap<String, OwnedValue>>, _> = c.call("GetSettings", &()) else { continue };
            let found = s
                .get("802-11-wireless")
                .and_then(|w| w.get("ssid"))
                .and_then(|v| Vec::<u8>::try_from(v.try_clone().ok()?).ok())
                .is_some_and(|bytes| bytes == ssid.as_bytes());
            if found {
                return Ok(Some(path));
            }
        }
        Ok(None)
    }

    /// Join `ssid` on `iface`. With no `psk`, a saved profile is activated
    /// (or an open network joined); with one, a new profile is made and
    /// activated — NetworkManager keeps it, as `nmcli dev wifi connect` does.
    /// Returns the active connection's path.
    pub fn connect_to(&self, iface: &str, ssid: &str, psk: Option<&str>) -> Result<String, String> {
        let dev = self.device(iface)?;
        let root = self.root()?;
        let any = OwnedObjectPath::try_from("/").map_err(|e| said("object path", e))?;
        if psk.is_none()
            && let Some(profile) = self.saved_profile(ssid)?
        {
            let active: OwnedObjectPath =
                root.call("ActivateConnection", &(&profile, &dev, &any)).map_err(|e| said("ActivateConnection", e))?;
            return Ok(active.to_string());
        }
        let mut wireless: HashMap<&str, Value> = HashMap::new();
        wireless.insert("ssid", Value::from(ssid.as_bytes().to_vec()));
        let mut settings: HashMap<&str, HashMap<&str, Value>> = HashMap::new();
        settings.insert("802-11-wireless", wireless);
        if let Some(psk) = psk {
            let mut security: HashMap<&str, Value> = HashMap::new();
            security.insert("key-mgmt", Value::from("wpa-psk"));
            security.insert("psk", Value::from(psk));
            settings.insert("802-11-wireless-security", security);
        }
        let (_profile, active): (OwnedObjectPath, OwnedObjectPath) =
            root.call("AddAndActivateConnection", &(settings, &dev, &any)).map_err(|e| said("AddAndActivateConnection", e))?;
        Ok(active.to_string())
    }
}
